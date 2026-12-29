use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::hash::hash_candidates;
use crate::model::{CopyVerdict, DuplicateGroup, Verdict};
use std::path::{Path, PathBuf};

type HashGroupKey = (String, i64);
type FileCopyInfo = (PathBuf, f64, f64);

pub fn find_duplicates(pool: &DbPool, min_size_bytes: i64) -> FrResult<Vec<DuplicateGroup>> {
    // Probe a sample of unhashed candidates: if any live on a network volume,
    // use a 60-second per-file timeout so a slow share cannot stall the whole run.
    let timeout = {
        let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
        let mut stmt = conn.prepare(
            "SELECT path FROM files WHERE sha256 IS NULL AND size_bytes >= ?1 LIMIT 1000"
        ).map_err(|e| FrError::Db(e.to_string()))?;
        let mut rows = stmt.query(rusqlite::params![min_size_bytes]).map_err(|e| FrError::Db(e.to_string()))?;
        let mut any_net = false;
        while let Some(r) = rows.next().map_err(|e| FrError::Db(e.to_string()))? {
            let p: String = r.get(0).unwrap();
            if crate::paths::is_network_volume(std::path::Path::new(&p)) { any_net = true; break; }
        }
        if any_net { Some(std::time::Duration::from_secs(60)) } else { None }
    };
    hash_candidates(pool, min_size_bytes, timeout)?;
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let mut stmt = conn
        .prepare(
            "SELECT sha256, size_bytes, path, created, modified
         FROM files
         WHERE sha256 IS NOT NULL AND size_bytes >= ?1
         ORDER BY sha256, path",
        )
        .map_err(|e| FrError::Db(e.to_string()))?;

    let mut rows = stmt
        .query(rusqlite::params![min_size_bytes])
        .map_err(|e| FrError::Db(e.to_string()))?;

    use std::collections::BTreeMap;
    let mut by_hash: BTreeMap<HashGroupKey, Vec<FileCopyInfo>> = BTreeMap::new();
    while let Some(r) = rows.next().map_err(|e| FrError::Db(e.to_string()))? {
        let sha: String = r.get(0).unwrap();
        let size: i64 = r.get(1).unwrap();
        let path: String = r.get(2).unwrap();
        let created: f64 = r.get(3).unwrap();
        let modified: f64 = r.get(4).unwrap();
        by_hash
            .entry((sha, size))
            .or_default()
            .push((PathBuf::from(path), created, modified));
    }

    let mut out = Vec::new();
    for ((sha, size), mut copies) in by_hash {
        if copies.len() < 2 {
            continue;
        }
        let keeper_idx = rank_keeper(&mut copies);
        let mut verdicts = Vec::with_capacity(copies.len());
        for (i, (p, created, modified)) in copies.iter().enumerate() {
            let v = if i == keeper_idx {
                Verdict::Keep
            } else {
                Verdict::Delete
            };
            let reason = match v {
                Verdict::Keep => reason_for_keeper(p),
                Verdict::Delete => reason_for_delete(p),
            };
            verdicts.push(CopyVerdict {
                path: p.clone(),
                modified: *modified,
                created: *created,
                verdict: v,
                reason,
            });
        }
        out.push(DuplicateGroup {
            sha256: sha,
            size_bytes: size,
            copy_count: verdicts.len(),
            copies: verdicts,
        });
    }
    Ok(out)
}

fn is_junk_leaning(path: &Path) -> bool {
    let s = path.to_string_lossy();
    for frag in ["/Downloads/", "/Desktop/", "/Temp/", "/tmp/", "/Trash/"] {
        if s.contains(frag) {
            return true;
        }
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    for sfx in ["(1)", "(2)", "(3)", "copy", "_copy", "_final", "_backup"] {
        if name.contains(sfx) {
            return true;
        }
    }
    false
}

fn rank_keeper(copies: &mut [FileCopyInfo]) -> usize {
    copies.sort_by(|a, b| {
        let aj = is_junk_leaning(&a.0) as u8;
        let bj = is_junk_leaning(&b.0) as u8;
        if aj != bj {
            return aj.cmp(&bj);
        }
        let al = a.0.components().count();
        let bl = b.0.components().count();
        if al != bl {
            return al.cmp(&bl);
        }
        if a.2 != b.2 {
            return a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal);
        }
        a.0.cmp(&b.0)
    });
    0
}

fn reason_for_keeper(path: &Path) -> String {
    let s = path.to_string_lossy();
    if !is_junk_leaning(path) {
        format!("preferred location, shortest path/earliest created ({})", s)
    } else {
        "best-of-cluster (all copies in junk-leaning locations)".into()
    }
}

fn reason_for_delete(path: &Path) -> String {
    let s = path.to_string_lossy();
    if s.contains("/Downloads/") {
        "duplicate in ~/Downloads (junk-leaning location)".into()
    } else if s.contains("/Desktop/") {
        "duplicate on ~/Desktop (junk-leaning location)".into()
    } else {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        for sfx in ["(1)", "(2)", "(3)", "copy", "_copy", "_final", "_backup"] {
            if name.contains(sfx) {
                return format!("duplicate with name-suffix '{sfx}'");
            }
        }
        "duplicate of keeper".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn two_identical_in_downloads_and_documents_keeper_is_documents() {
        let td = tempfile::tempdir().unwrap();
        let docs = td.path().join("Documents");
        let dls = td.path().join("Downloads");
        fs::create_dir_all(&docs).unwrap();
        fs::create_dir_all(&dls).unwrap();
        fs::write(docs.join("r.pdf"), b"identical bytes").unwrap();
        fs::write(dls.join("r.pdf"), b"identical bytes").unwrap();
        fs::write(td.path().join("unique.txt"), b"other").unwrap();

        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();

        let groups = find_duplicates(&pool, 0).unwrap();
        assert_eq!(groups.len(), 1);
        let g = &groups[0];
        assert_eq!(g.copy_count, 2);
        let keeper = g.copies.iter().find(|c| c.verdict == Verdict::Keep).unwrap();
        assert!(keeper.path.to_string_lossy().contains("/Documents/"));
    }
}
