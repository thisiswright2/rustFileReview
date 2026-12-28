use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::model::QuarantineEntry;
use crate::paths::{is_readonly_volume, normalize_path, volume_root};
use crate::safety::{default_excludes, is_excluded};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub struct QuarantineResult {
    pub batch_id: String,
    pub moved: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

#[derive(Debug)]
pub struct RestoreResult {
    pub restored: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64()
}

fn app_state_quarantine_dir() -> PathBuf {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    home.join("Library/Application Support/filereview/quarantine")
}

fn quarantine_root_for(path: &Path) -> FrResult<PathBuf> {
    let vol = volume_root(path)?;
    if vol == Path::new("/") {
        Ok(app_state_quarantine_dir())
    } else {
        Ok(vol.join(".filereview_quarantine"))
    }
}

pub fn quarantine_files(pool: &DbPool, paths: &[PathBuf], reason: &str) -> FrResult<QuarantineResult> {
    let batch_id = uuid::Uuid::new_v4().to_string();
    let moved_at = now();
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let excludes = default_excludes(&home);

    // Pre-flight pass: check excludes and normalize every path before moving
    // any file.  This prevents a partial-commit where some files are already
    // renamed when an excluded path is later detected.
    // Safety check is performed on the user-supplied path (pre-canonicalization)
    // so that /System/foo is rejected based on what the caller passes, without
    // resolving macOS symlinks like /tmp -> /private/tmp.
    let mut normed_paths: Vec<PathBuf> = Vec::with_capacity(paths.len());
    for p in paths {
        if is_excluded(p, &excludes) {
            return Err(FrError::Safety(format!(
                "refuse to quarantine excluded path: {}",
                p.display()
            )));
        }
        let norm = normalize_path(p)?;
        normed_paths.push(norm);
    }

    let mut moved = Vec::new();
    let mut failed: Vec<(PathBuf, String)> = Vec::new();
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;

    for norm in normed_paths {
        let qroot = quarantine_root_for(&norm)?;
        if is_readonly_volume(&norm) {
            failed.push((norm.clone(), "readonly_volume".into()));
            continue;
        }
        let rel = norm.strip_prefix("/").unwrap_or(&norm);
        let dest = qroot.join(&batch_id).join(rel);
        if let Some(parent) = dest.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                failed.push((norm.clone(), format!("{e}")));
                continue;
            }
        }
        match std::fs::rename(&norm, &dest) {
            Ok(()) => {
                conn.execute(
                    "INSERT INTO quarantine(batch_id, moved_at, original_path, quarantine_path, reason) VALUES (?1, ?2, ?3, ?4, ?5)",
                    rusqlite::params![
                        batch_id,
                        moved_at,
                        norm.to_string_lossy().as_ref(),
                        dest.to_string_lossy().as_ref(),
                        reason
                    ],
                )
                .map_err(|e| FrError::Db(e.to_string()))?;
                conn.execute(
                    "DELETE FROM files WHERE path = ?1",
                    rusqlite::params![norm.to_string_lossy().as_ref()],
                )
                .map_err(|e| FrError::Db(e.to_string()))?;
                moved.push(norm);
            }
            Err(e) => failed.push((norm.clone(), format!("{e}"))),
        }
    }

    Ok(QuarantineResult { batch_id, moved, failed })
}

pub fn restore_from_quarantine(pool: &DbPool, batch_id: &str) -> FrResult<RestoreResult> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let mut stmt = conn
        .prepare(
            "SELECT manifest_id, original_path, quarantine_path FROM quarantine
             WHERE batch_id = ?1 AND restored_at IS NULL AND deleted_at IS NULL",
        )
        .map_err(|e| FrError::Db(e.to_string()))?;
    let rows: Vec<(i64, String, String)> = stmt
        .query_map(rusqlite::params![batch_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .map_err(|e| FrError::Db(e.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| FrError::Db(e.to_string()))?;

    let mut restored = Vec::new();
    let mut failed = Vec::new();
    for (mid, orig, qpath) in rows {
        let o = PathBuf::from(&orig);
        let q = PathBuf::from(&qpath);
        if o.exists() {
            failed.push((o, "destination_exists".into()));
            continue;
        }
        if let Some(parent) = o.parent() {
            if !parent.exists() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    failed.push((o, format!("{e}")));
                    continue;
                }
            }
        }
        match std::fs::rename(&q, &o) {
            Ok(()) => {
                conn.execute(
                    "UPDATE quarantine SET restored_at = ?1 WHERE manifest_id = ?2",
                    rusqlite::params![now(), mid],
                )
                .map_err(|e| FrError::Db(e.to_string()))?;
                restored.push(o);
            }
            Err(e) => failed.push((o, format!("{e}"))),
        }
    }
    Ok(RestoreResult { restored, failed })
}

pub fn list_quarantine(pool: &DbPool, active_only: bool) -> FrResult<Vec<QuarantineEntry>> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let sql = if active_only {
        "SELECT manifest_id, batch_id, moved_at, original_path, quarantine_path, reason, restored_at, deleted_at \
         FROM quarantine WHERE restored_at IS NULL AND deleted_at IS NULL ORDER BY moved_at DESC"
    } else {
        "SELECT manifest_id, batch_id, moved_at, original_path, quarantine_path, reason, restored_at, deleted_at \
         FROM quarantine ORDER BY moved_at DESC"
    };
    let mut stmt = conn.prepare(sql).map_err(|e| FrError::Db(e.to_string()))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(QuarantineEntry {
                manifest_id: r.get(0)?,
                batch_id: r.get(1)?,
                moved_at: r.get(2)?,
                original_path: PathBuf::from(r.get::<_, String>(3)?),
                quarantine_path: PathBuf::from(r.get::<_, String>(4)?),
                reason: r.get(5)?,
                restored_at: r.get(6)?,
                deleted_at: r.get(7)?,
            })
        })
        .map_err(|e| FrError::Db(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| FrError::Db(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    fn home() -> PathBuf {
        PathBuf::from(std::env::var("HOME").unwrap())
    }

    #[test]
    fn quarantine_then_restore_round_trip() {
        let td = tempfile::tempdir_in(home().join("Documents")).unwrap();
        let root = td.path();
        let a = root.join("a.txt");
        let b = root.join("b.txt");
        fs::write(&a, b"A").unwrap();
        fs::write(&b, b"B").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, root, &ScanOptions { gc: true, thread_count: None }).unwrap();

        let r = quarantine_files(&pool, &[a.clone(), b.clone()], "test").unwrap();
        assert_eq!(r.moved.len(), 2);
        assert!(!a.exists() && !b.exists());

        let rr = restore_from_quarantine(&pool, &r.batch_id).unwrap();
        assert_eq!(rr.restored.len(), 2);
        assert!(a.exists() && b.exists());
    }

    #[test]
    fn rejects_excluded_path() {
        let pool = open_in_memory().unwrap();
        let r = quarantine_files(&pool, &[PathBuf::from("/System/foo")], "x");
        assert!(matches!(r, Err(FrError::Safety(_))));
    }

    #[test]
    fn list_quarantine_filters_active() {
        let td = tempfile::tempdir_in(home().join("Documents")).unwrap();
        let a = td.path().join("a.txt");
        fs::write(&a, b"A").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        let r = quarantine_files(&pool, std::slice::from_ref(&a), "x").unwrap();
        let active = list_quarantine(&pool, true).unwrap();
        assert_eq!(active.len(), 1);
        restore_from_quarantine(&pool, &r.batch_id).unwrap();
        let active2 = list_quarantine(&pool, true).unwrap();
        assert_eq!(active2.len(), 0);
        let all = list_quarantine(&pool, false).unwrap();
        assert_eq!(all.len(), 1);
    }

    /// Verifies the pre-flight guarantee: if any path in the batch is excluded,
    /// the function returns Err(FrError::Safety) and no file on disk is touched.
    #[test]
    fn preflight_excludes_leaves_valid_files_untouched() {
        let td = tempfile::tempdir_in(home().join("Documents")).unwrap();
        let root = td.path();
        let valid1 = root.join("valid1.txt");
        let valid2 = root.join("valid2.txt");
        fs::write(&valid1, b"V1").unwrap();
        fs::write(&valid2, b"V2").unwrap();

        let pool = open_in_memory().unwrap();
        // The excluded path does not need to exist on disk — safety check is on
        // the raw path string, not the filesystem.
        let paths = vec![valid1.clone(), PathBuf::from("/System/foo")];
        let result = quarantine_files(&pool, &paths, "test");

        assert!(
            matches!(result, Err(FrError::Safety(_))),
            "expected Safety error, got: {:?}",
            result
        );
        // Both real files must still be on disk — nothing was moved.
        assert!(valid1.exists(), "valid1 should not have been moved");
        assert!(valid2.exists(), "valid2 should not have been moved");
    }
}
