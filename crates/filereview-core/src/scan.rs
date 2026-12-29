use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::model::FileRow;
use crate::safety::{default_excludes, is_excluded, is_skipped_file};
use jwalk::WalkDir;
use rusqlite::Connection;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub struct ScanOptions {
    pub gc: bool,
    pub thread_count: Option<usize>,
}

impl ScanOptions {
    /// Build a `ScanOptions` with network-aware GC default.
    ///
    /// `override_gc`: `Some(true/false)` if the caller explicitly set a GC
    /// flag; `None` to let the network check decide (GC is disabled on
    /// network volumes to avoid accidental row removal during partial scans).
    pub fn for_root(root: &Path, override_gc: Option<bool>) -> Self {
        let gc = override_gc.unwrap_or_else(|| !crate::paths::is_network_volume(root));
        Self { gc, thread_count: None }
    }
}

#[derive(Debug, Default)]
pub struct ScanReport {
    pub files_seen: u64,
    pub files_added: u64,
    pub files_updated: u64,
    pub files_removed: u64,
    pub elapsed_seconds: f64,
}

fn systime_to_f64(t: SystemTime) -> f64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn uid_to_name(uid: u32) -> Option<String> {
    users::get_user_by_uid(uid).map(|u| u.name().to_string_lossy().into_owned())
}

fn mime_of(path: &Path) -> Option<String> {
    infer::get_from_path(path).ok().flatten().map(|k| k.mime_type().to_string())
}

pub fn scan(pool: &DbPool, root: &Path, opts: &ScanOptions) -> FrResult<ScanReport> {
    let started = Instant::now();
    let scan_start_ts = systime_to_f64(SystemTime::now());

    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let excludes = default_excludes(&home);
    let threads = opts.thread_count.unwrap_or_else(num_cpus::get).max(1);
    let threads = {
        let base = threads;
        if crate::paths::is_network_volume(root) { base.min(2) } else { base }
    };

    let root_owned = root.to_path_buf();
    let walker = WalkDir::new(root)
        .parallelism(jwalk::Parallelism::RayonNewPool(threads))
        .skip_hidden(false)
        .process_read_dir(move |_, _, _, children| {
            children.retain(|res| {
                if let Ok(entry) = res {
                    let p = entry.path();
                    // Only apply system-prefix exclusions to paths that are NOT under
                    // the scan root (e.g., the root itself is in /var/tmp on macOS).
                    // Segment-level exclusions (node_modules, .git, etc.) still apply.
                    if !p.starts_with(&root_owned) && is_excluded(&p, &excludes) {
                        return false;
                    }
                    if p.starts_with(&root_owned) && is_excluded(&p, &excludes) {
                        // Within the root: only reject on segment matches, not prefix.
                        // Re-check using only segment rules by seeing if the relative
                        // path components hit a banned segment.
                        let rel = p.strip_prefix(&root_owned).unwrap_or(&p);
                        let hits_segment = rel.components().any(|c| {
                            let os = c.as_os_str().to_string_lossy();
                            let os_lower = os.to_lowercase();
                            excludes.segments.iter().any(|s| s.to_lowercase() == os_lower)
                                || excludes
                                    .segment_suffixes
                                    .iter()
                                    .any(|sfx| os_lower.ends_with(sfx))
                        });
                        return !hits_segment;
                    }
                }
                true
            });
        });

    let mut seen: u64 = 0;
    let mut added: u64 = 0;
    let mut updated: u64 = 0;

    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    conn.execute("BEGIN", []).map_err(|e| FrError::Db(e.to_string()))?;

    for entry in walker.into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let home2 = PathBuf::from(std::env::var("HOME").unwrap_or_default());
        let set = default_excludes(&home2);
        if is_skipped_file(&name, &set) {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let size = meta.len() as i64;
        let modified = meta.modified().map(systime_to_f64).unwrap_or(0.0);

        seen += 1;

        if let Some(existing) = get_file_by_path(&conn, &path)? {
            if existing.size_bytes == size && (existing.modified - modified).abs() < 0.0005 {
                conn.execute(
                    "UPDATE files SET accessed = ?1, last_scanned = ?2 WHERE path = ?3",
                    rusqlite::params![
                        meta.accessed().map(systime_to_f64).unwrap_or(0.0),
                        scan_start_ts,
                        path.to_string_lossy(),
                    ],
                )
                .map_err(|e| FrError::Db(e.to_string()))?;
                continue;
            } else {
                updated += 1;
            }
        } else {
            added += 1;
        }

        let parent = path.parent().unwrap_or(Path::new("")).to_path_buf();
        let ext = path
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase());
        let created = meta.created().map(systime_to_f64).unwrap_or(0.0);
        let accessed = meta.accessed().map(systime_to_f64).unwrap_or(0.0);
        let uid = meta.uid() as i64;
        let owner_name = uid_to_name(meta.uid());
        let mime = mime_of(&path);

        let row = FileRow {
            path: path.clone(),
            parent_dir: parent,
            name,
            extension: ext,
            mime,
            size_bytes: size,
            created,
            modified,
            accessed,
            owner_uid: Some(uid),
            owner_name,
            sha256: None,
            metadata_json: None,
            ai_description: None,
            last_scanned: scan_start_ts,
        };
        upsert_file(&conn, &row)?;
    }

    let mut removed: u64 = 0;
    if opts.gc {
        let root_prefix = format!("{}%", root.to_string_lossy());
        let changes = conn
            .execute(
                "DELETE FROM files WHERE path LIKE ?1 AND last_scanned < ?2",
                rusqlite::params![root_prefix, scan_start_ts],
            )
            .map_err(|e| FrError::Db(e.to_string()))?;
        removed = changes as u64;
    }

    conn.execute("COMMIT", []).map_err(|e| FrError::Db(e.to_string()))?;

    Ok(ScanReport {
        files_seen: seen,
        files_added: added,
        files_updated: updated,
        files_removed: removed,
        elapsed_seconds: started.elapsed().as_secs_f64(),
    })
}

pub fn upsert_file(conn: &Connection, row: &FileRow) -> FrResult<()> {
    conn.execute(
        "INSERT INTO files(path, parent_dir, name, extension, mime, size_bytes, created, modified, accessed, owner_uid, owner_name, sha256, metadata_json, ai_description, last_scanned)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
         ON CONFLICT(path) DO UPDATE SET
            parent_dir=excluded.parent_dir, name=excluded.name, extension=excluded.extension,
            mime=excluded.mime, size_bytes=excluded.size_bytes, created=excluded.created,
            modified=excluded.modified, accessed=excluded.accessed,
            owner_uid=excluded.owner_uid, owner_name=excluded.owner_name,
            last_scanned=excluded.last_scanned",
        rusqlite::params![
            row.path.to_string_lossy(),
            row.parent_dir.to_string_lossy(),
            row.name,
            row.extension,
            row.mime,
            row.size_bytes,
            row.created,
            row.modified,
            row.accessed,
            row.owner_uid,
            row.owner_name,
            row.sha256,
            row.metadata_json,
            row.ai_description,
            row.last_scanned,
        ],
    ).map_err(|e| FrError::Db(e.to_string()))?;
    Ok(())
}

pub fn get_file_by_path(conn: &Connection, path: &Path) -> FrResult<Option<FileRow>> {
    let mut stmt = conn.prepare(
        "SELECT path, parent_dir, name, extension, mime, size_bytes, created, modified, accessed, owner_uid, owner_name, sha256, metadata_json, ai_description, last_scanned FROM files WHERE path = ?1"
    ).map_err(|e| FrError::Db(e.to_string()))?;
    let mut rows = stmt.query(rusqlite::params![path.to_string_lossy()])
        .map_err(|e| FrError::Db(e.to_string()))?;
    if let Some(r) = rows.next().map_err(|e| FrError::Db(e.to_string()))? {
        Ok(Some(FileRow {
            path: std::path::PathBuf::from(r.get::<_, String>(0).unwrap()),
            parent_dir: std::path::PathBuf::from(r.get::<_, String>(1).unwrap()),
            name: r.get(2).unwrap(),
            extension: r.get(3).unwrap(),
            mime: r.get(4).unwrap(),
            size_bytes: r.get(5).unwrap(),
            created: r.get(6).unwrap(),
            modified: r.get(7).unwrap(),
            accessed: r.get(8).unwrap(),
            owner_uid: r.get(9).unwrap(),
            owner_name: r.get(10).unwrap(),
            sha256: r.get(11).unwrap(),
            metadata_json: r.get(12).unwrap(),
            ai_description: r.get(13).unwrap(),
            last_scanned: r.get(14).unwrap(),
        }))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod for_root_tests {
    use super::*;

    #[test]
    fn for_root_local_default_gc_true() {
        // A local temp-dir path is never a network volume, so GC should default to true.
        let td = tempfile::tempdir().unwrap();
        let opts = ScanOptions::for_root(td.path(), None);
        assert!(opts.gc, "local path should default to gc=true");
    }

    #[test]
    fn for_root_explicit_gc_override_wins() {
        let td = tempfile::tempdir().unwrap();
        // Explicit Some(false) must override regardless of path type.
        let opts = ScanOptions::for_root(td.path(), Some(false));
        assert!(!opts.gc, "explicit gc=false must win over local-path default");
        // Explicit Some(true) must also win.
        let opts2 = ScanOptions::for_root(td.path(), Some(true));
        assert!(opts2.gc, "explicit gc=true must win");
    }

    // for_root_network_default is documented here but cannot be asserted without
    // a real network mount — is_network_volume returns false for non-existent
    // /Volumes/<name> paths, so the gc would be true for a fake path.
    // This test is a no-op placeholder; the real guard fires on live mounts only.
    #[test]
    fn for_root_network_default_docs_only() {
        let fake = std::path::PathBuf::from("/Volumes/FakeNetworkDrive/data");
        let opts = ScanOptions::for_root(&fake, None);
        // On a machine without this mount, is_network_volume returns false → gc=true.
        // On a machine with the mount it would be false → gc=false.
        // Either is acceptable; we just confirm the helper doesn't panic.
        let _ = opts.gc;
    }
}

#[cfg(test)]
mod scan_tests {
    use super::*;
    use crate::db::open_in_memory;
    use std::fs;

    #[test]
    fn scans_three_files_then_sees_change_on_rescan() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        fs::write(root.join("a.txt"), b"alpha").unwrap();
        fs::write(root.join("b.txt"), b"beta").unwrap();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("sub/c.txt"), b"gamma").unwrap();

        let pool = open_in_memory().unwrap();
        let rep = scan(&pool, root, &ScanOptions { gc: true, thread_count: Some(2) }).unwrap();
        assert_eq!(rep.files_seen, 3);
        assert_eq!(rep.files_added, 3);
        assert_eq!(rep.files_updated, 0);

        // Change one file
        std::thread::sleep(std::time::Duration::from_millis(1100)); // ensure mtime change on HFS/APFS
        fs::write(root.join("a.txt"), b"alpha-v2-longer").unwrap();

        let rep2 = scan(&pool, root, &ScanOptions { gc: true, thread_count: Some(2) }).unwrap();
        assert_eq!(rep2.files_seen, 3);
        assert_eq!(rep2.files_updated, 1);
        assert_eq!(rep2.files_added, 0);
    }

    #[test]
    fn gc_removes_deleted_files() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        fs::write(root.join("a.txt"), b"a").unwrap();
        fs::write(root.join("b.txt"), b"b").unwrap();

        let pool = open_in_memory().unwrap();
        scan(&pool, root, &ScanOptions { gc: true, thread_count: None }).unwrap();

        fs::remove_file(root.join("a.txt")).unwrap();
        let rep = scan(&pool, root, &ScanOptions { gc: true, thread_count: None }).unwrap();
        assert_eq!(rep.files_removed, 1);
    }

    #[test]
    fn gc_disabled_keeps_rows() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        fs::write(root.join("a.txt"), b"a").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, root, &ScanOptions { gc: false, thread_count: None }).unwrap();
        fs::remove_file(root.join("a.txt")).unwrap();
        let rep = scan(&pool, root, &ScanOptions { gc: false, thread_count: None }).unwrap();
        assert_eq!(rep.files_removed, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use std::path::PathBuf;

    fn sample_row() -> FileRow {
        FileRow {
            path: PathBuf::from("/tmp/x.txt"),
            parent_dir: PathBuf::from("/tmp"),
            name: "x.txt".into(),
            extension: Some("txt".into()),
            mime: Some("text/plain".into()),
            size_bytes: 42,
            created: 1.0, modified: 2.0, accessed: 3.0,
            owner_uid: Some(501), owner_name: Some("tester".into()),
            sha256: None, metadata_json: None, ai_description: None,
            last_scanned: 4.0,
        }
    }

    #[test]
    fn upsert_and_fetch() {
        let pool = open_in_memory().unwrap();
        let conn = pool.0.get().unwrap();
        upsert_file(&conn, &sample_row()).unwrap();
        let got = get_file_by_path(&conn, Path::new("/tmp/x.txt")).unwrap().unwrap();
        assert_eq!(got.size_bytes, 42);
        assert_eq!(got.extension.as_deref(), Some("txt"));
    }

    #[test]
    fn upsert_updates_existing() {
        let pool = open_in_memory().unwrap();
        let conn = pool.0.get().unwrap();
        upsert_file(&conn, &sample_row()).unwrap();
        let mut r2 = sample_row();
        r2.size_bytes = 100;
        upsert_file(&conn, &r2).unwrap();
        let got = get_file_by_path(&conn, Path::new("/tmp/x.txt")).unwrap().unwrap();
        assert_eq!(got.size_bytes, 100);
    }
}
