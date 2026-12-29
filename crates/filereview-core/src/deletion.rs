use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::paths::{is_network_volume, normalize_path};
use crate::safety::{default_excludes, is_excluded};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const TOKEN_TTL_SECS: f64 = 300.0;

#[derive(Debug, Serialize, Deserialize)]
pub struct DeleteTokenPayload {
    pub token: String,
    pub file_count: usize,
    pub total_bytes: i64,
    pub sample_paths: Vec<PathBuf>,
    pub warning: Option<String>,
}

#[derive(Debug)]
pub struct DeleteResult {
    pub deleted: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64()
}

pub fn prepare_delete(pool: &DbPool, paths: &[PathBuf]) -> FrResult<DeleteTokenPayload> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let excludes = default_excludes(&home);
    let mut normalized = Vec::with_capacity(paths.len());
    let mut network_hits: Vec<PathBuf> = Vec::new();
    let mut total: i64 = 0;
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    for p in paths {
        let n = normalize_path(p)?;
        if is_excluded(&n, &excludes) {
            return Err(FrError::Safety(format!("refuse to delete excluded path: {}", n.display())));
        }
        let in_files: i64 = conn.query_row(
            "SELECT COALESCE((SELECT size_bytes FROM files WHERE path = ?1), -1)",
            rusqlite::params![n.to_string_lossy()], |r| r.get(0)
        ).unwrap_or(-1);
        let in_quarantine: i64 = conn.query_row(
            "SELECT COALESCE((SELECT 1 FROM quarantine WHERE quarantine_path = ?1 AND deleted_at IS NULL AND restored_at IS NULL LIMIT 1), 0)",
            rusqlite::params![n.to_string_lossy()], |r| r.get(0)
        ).unwrap_or(0);
        if in_files < 0 && in_quarantine == 0 {
            return Err(FrError::NotFound(format!("not in files or quarantine: {}", n.display())));
        }
        if in_files > 0 { total += in_files; }
        if is_network_volume(&n) { network_hits.push(n.clone()); }
        normalized.push(n);
    }
    let token = uuid::Uuid::new_v4().to_string();
    let paths_json = serde_json::to_string(&normalized).unwrap();
    conn.execute(
        "INSERT INTO delete_tokens(token, created_at, paths_json) VALUES (?1, ?2, ?3)",
        rusqlite::params![token, now(), paths_json],
    ).map_err(|e| FrError::Db(e.to_string()))?;
    let sample = normalized.iter().take(5).cloned().collect();
    let warning = if network_hits.is_empty() {
        None
    } else {
        let shares: std::collections::BTreeSet<_> = network_hits.iter()
            .filter_map(|p| p.strip_prefix("/Volumes/").ok()
                .and_then(|r| r.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned())))
            .collect();
        Some(format!("paths on network share(s) {:?} — other users may depend on these files", shares))
    };
    Ok(DeleteTokenPayload {
        token,
        file_count: normalized.len(),
        total_bytes: total,
        sample_paths: sample,
        warning,
    })
}

pub fn delete_files(pool: &DbPool, token: &str) -> FrResult<DeleteResult> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let (paths_json, created_at, consumed_at): (String, f64, Option<f64>) = conn.query_row(
        "SELECT paths_json, created_at, consumed_at FROM delete_tokens WHERE token = ?1",
        rusqlite::params![token],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).map_err(|_| FrError::Invalid("unknown delete token".into()))?;
    if consumed_at.is_some() {
        return Err(FrError::Invalid("token already consumed".into()));
    }
    if now() - created_at > TOKEN_TTL_SECS {
        return Err(FrError::Invalid("token expired".into()));
    }
    let paths: Vec<PathBuf> = serde_json::from_str(&paths_json)
        .map_err(|e| FrError::Invalid(format!("bad token payload: {e}")))?;
    let mut deleted = Vec::new();
    let mut failed = Vec::new();
    for p in paths {
        match trash::delete(&p) {
            Ok(()) => {
                conn.execute("DELETE FROM files WHERE path = ?1", rusqlite::params![p.to_string_lossy()])
                    .map_err(|e| FrError::Db(e.to_string()))?;
                conn.execute(
                    "UPDATE quarantine SET deleted_at = ?1 WHERE quarantine_path = ?2",
                    rusqlite::params![now(), p.to_string_lossy()],
                ).map_err(|e| FrError::Db(e.to_string()))?;
                deleted.push(p);
            }
            Err(e) => failed.push((p, format!("{e}"))),
        }
    }
    conn.execute("UPDATE delete_tokens SET consumed_at = ?1 WHERE token = ?2",
        rusqlite::params![now(), token])
        .map_err(|e| FrError::Db(e.to_string()))?;
    Ok(DeleteResult { deleted, failed })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;
    use std::path::PathBuf;

    fn home() -> PathBuf {
        PathBuf::from(std::env::var("HOME").unwrap())
    }

    #[test]
    fn delete_requires_valid_token() {
        let pool = open_in_memory().unwrap();
        assert!(delete_files(&pool, "nope").is_err());
    }

    #[test]
    fn prepare_then_delete_sends_to_trash() {
        let td = tempfile::tempdir_in(home().join("Documents")).unwrap();
        let p = td.path().join("doomed.txt");
        fs::write(&p, b"gone").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        let tok = prepare_delete(&pool, std::slice::from_ref(&p)).unwrap();
        assert_eq!(tok.file_count, 1);
        let r = delete_files(&pool, &tok.token).unwrap();
        assert_eq!(r.deleted.len(), 1);
        assert!(!p.exists());
        // token should not be reusable
        assert!(delete_files(&pool, &tok.token).is_err());
    }

    #[test]
    fn rejects_excluded_path() {
        let pool = open_in_memory().unwrap();
        assert!(matches!(prepare_delete(&pool, &[PathBuf::from("/System/foo")]), Err(FrError::Safety(_))));
    }
}
