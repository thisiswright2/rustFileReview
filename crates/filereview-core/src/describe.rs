use crate::config::{load_or_create, DescriptionContext};
use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::providers::build_provider;
use crate::scan::get_file_by_path;
use chrono::{TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub enum DescribeDepth {
    Peek,
    Ai { cap_bytes: usize },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DescriptionResult {
    pub path: PathBuf,
    pub description: String,
    pub provider: String,
    pub model: String,
    pub elapsed_seconds: f64,
}

pub fn generate_description(pool: &DbPool, path: &Path) -> FrResult<DescriptionResult> {
    let started = Instant::now();
    let cfg = load_or_create()?;
    let provider = build_provider(&cfg)?;

    // Peek first so metadata_json is cached.
    let peek = describe_file(pool, path, DescribeDepth::Peek)?;

    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let row = get_file_by_path(&conn, path)?
        .ok_or_else(|| FrError::NotFound(format!("not in files: {}", path.display())))?;

    // Build a snippet for text-like files; omit for large binaries.
    let snippet = if let Some(mime) = row.mime.as_deref() {
        if mime.starts_with("text/") && row.size_bytes < 8_000_000 {
            use std::io::Read;
            let mut f = std::fs::File::open(path)?;
            let mut buf = vec![0u8; cfg.ollama.max_input_chars];
            let n = f.read(&mut buf).unwrap_or(0);
            buf.truncate(n);
            Some(String::from_utf8_lossy(&buf).into_owned())
        } else {
            None
        }
    } else {
        None
    };

    let modified_iso = {
        let secs = row.modified as i64;
        Utc.timestamp_opt(secs, 0)
            .single()
            .map(|d| d.to_rfc3339())
            .unwrap_or_default()
    };

    let ctx = DescriptionContext {
        path: path.to_path_buf(),
        name: row.name.clone(),
        mime: row.mime.clone(),
        size_bytes: row.size_bytes,
        modified_iso,
        metadata_json: Some(serde_json::to_string(&peek).unwrap_or_default()),
        snippet,
    };

    let description = provider.generate(&ctx)?;
    if description == "__USE_DESCRIBE_FILE_AI__" {
        return Err(FrError::Invalid(
            "config says provider=claude_snippet — use describe_file(ai) + annotate_file instead"
                .into(),
        ));
    }

    conn.execute(
        "UPDATE files SET ai_description = ?1 WHERE path = ?2",
        rusqlite::params![description, path.to_string_lossy()],
    )
    .map_err(|e| FrError::Db(e.to_string()))?;

    Ok(DescriptionResult {
        path: path.to_path_buf(),
        description,
        provider: provider.name().to_string(),
        model: provider.model().to_string(),
        elapsed_seconds: started.elapsed().as_secs_f64(),
    })
}

pub fn describe_many(
    pool: &DbPool,
    where_sql: &str,
    limit: usize,
) -> FrResult<Vec<DescriptionResult>> {
    let rows = crate::query::query(pool, where_sql, limit as i64)?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        match generate_description(pool, &r.path) {
            Ok(res) => out.push(res),
            Err(e) => {
                tracing::warn!("describe_many: {} failed: {}", r.path.display(), e);
            }
        }
    }
    Ok(out)
}

pub fn describe_file(pool: &DbPool, path: &Path, depth: DescribeDepth) -> FrResult<Value> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let row = get_file_by_path(&conn, path)?
        .ok_or_else(|| FrError::NotFound(format!("not in files: {}", path.display())))?;

    // Skip extraction for large files on network volumes to avoid blocking on slow I/O.
    let over_net = crate::paths::is_network_volume(path) && row.size_bytes > 100 * 1024 * 1024;
    if over_net {
        let v = serde_json::json!({
            "extractor": "skipped",
            "skipped": "size_over_network",
            "size_bytes": row.size_bytes
        });
        conn.execute(
            "UPDATE files SET metadata_json = ?1 WHERE path = ?2",
            rusqlite::params![v.to_string(), path.to_string_lossy()]
        ).map_err(|e| FrError::Db(e.to_string()))?;
        return match depth {
            DescribeDepth::Peek => Ok(v),
            DescribeDepth::Ai { .. } => Ok(serde_json::json!({ "peek": v, "snippet": null })),
        };
    }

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
mod generate_tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn surfaces_unreachable_ollama_cleanly() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("a.txt");
        fs::write(&p, "hello").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();

        // Back up existing config before clobbering it.
        let cfg_path = dirs::data_dir()
            .unwrap()
            .join("filereview/config.toml");
        let bak_path = cfg_path.with_extension("toml.bak");
        let had_config = cfg_path.exists();
        if had_config {
            fs::copy(&cfg_path, &bak_path).unwrap();
        }

        // Point config at an unreachable Ollama for this test.
        let mut cfg = crate::config::AiConfig::default();
        cfg.ollama.url = "http://127.0.0.1:1".into();
        cfg.ollama.timeout_secs = 2;
        crate::config::save(&cfg).unwrap();

        let r = generate_description(&pool, &p);

        // Restore original config regardless of test outcome.
        if had_config {
            let _ = fs::copy(&bak_path, &cfg_path);
            let _ = fs::remove_file(&bak_path);
        } else {
            let _ = fs::remove_file(&cfg_path);
        }

        assert!(r.is_err());
        assert!(
            r.unwrap_err().to_string().contains("ollama not reachable"),
            "expected 'ollama not reachable' in error"
        );
    }
}

#[cfg(test)]
mod describe_tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    /// Task 12.3: local files over 100 MB must NOT trigger the network skip gate.
    /// We create a sparse 101 MB file, scan it, and confirm describe_file returns
    /// real extractor output (not "skipped").
    #[test]
    fn size_skip_is_opt_in_for_local() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("big_local.bin");
        // Create a sparse file — set_len extends without writing data, so this is fast.
        {
            let f = fs::File::create(&p).unwrap();
            f.set_len(101 * 1024 * 1024).unwrap();
        }
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        let v = describe_file(&pool, &p, DescribeDepth::Peek).unwrap();
        // The file is local — the network gate must not fire.
        assert_ne!(
            v["skipped"].as_str(),
            Some("size_over_network"),
            "local 101 MB file must not be skipped by the network size gate"
        );
    }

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
