use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::scan::get_file_by_path;
use serde_json::Value;
use std::path::Path;

pub enum DescribeDepth {
    Peek,
    Ai { cap_bytes: usize },
}

pub fn describe_file(pool: &DbPool, path: &Path, depth: DescribeDepth) -> FrResult<Value> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let row = get_file_by_path(&conn, path)?
        .ok_or_else(|| FrError::NotFound(format!("not in files: {}", path.display())))?;
    let peek = if let Some(cached) = &row.metadata_json {
        serde_json::from_str(cached).unwrap_or_else(|_| serde_json::json!({}))
    } else {
        let v = filereview_extract::extract_peek(path, row.mime.as_deref(), row.extension.as_deref())
            .map_err(|e| FrError::Invalid(e.to_string()))?;
        let s = serde_json::to_string(&v).unwrap();
        conn.execute(
            "UPDATE files SET metadata_json = ?1 WHERE path = ?2",
            rusqlite::params![s, path.to_string_lossy()],
        )
        .map_err(|e| FrError::Db(e.to_string()))?;
        v
    };
    match depth {
        DescribeDepth::Peek => Ok(peek),
        DescribeDepth::Ai { cap_bytes } => {
            let snippet = filereview_extract::extract_ai_snippet(path, cap_bytes)
                .map_err(|e| FrError::Invalid(e.to_string()))?;
            Ok(serde_json::json!({ "peek": peek, "snippet": snippet }))
        }
    }
}

pub fn annotate_file(pool: &DbPool, path: &Path, description: &str) -> FrResult<()> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let n = conn.execute(
        "UPDATE files SET ai_description = ?1 WHERE path = ?2",
        rusqlite::params![description, path.to_string_lossy()],
    ).map_err(|e| FrError::Db(e.to_string()))?;
    if n == 0 {
        return Err(FrError::NotFound(format!("no such file row: {}", path.display())));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn annotate_stores_description() {
        let td = tempfile::tempdir().unwrap();
        fs::write(td.path().join("a.txt"), b"x").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        annotate_file(&pool, &td.path().join("a.txt"), "hello").unwrap();
        let rows = crate::query::query(&pool, "name = 'a.txt'", 1).unwrap();
        assert_eq!(rows[0].ai_description.as_deref(), Some("hello"));
    }
}

#[cfg(test)]
mod describe_tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn text_peek_caches_and_returns() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("a.txt");
        fs::write(&p, "hello\nworld\n").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        let v = describe_file(&pool, &p, DescribeDepth::Peek).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("text"));
        assert_eq!(v["line_count"].as_u64(), Some(2));

        let conn = pool.0.get().unwrap();
        let cached: Option<String> = conn
            .query_row(
                "SELECT metadata_json FROM files WHERE path = ?1",
                rusqlite::params![p.to_string_lossy()],
                |r| r.get(0),
            )
            .unwrap();
        assert!(cached.is_some());
    }

    #[test]
    fn ai_returns_capped_snippet() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("a.txt");
        fs::write(&p, "x".repeat(70_000)).unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        let v = describe_file(&pool, &p, DescribeDepth::Ai { cap_bytes: 32 * 1024 }).unwrap();
        let s = v["snippet"]["snippet_text"].as_str().unwrap();
        assert_eq!(s.len(), 32 * 1024);
    }
}
