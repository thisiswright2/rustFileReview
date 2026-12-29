use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn compute_stats(pool: &DbPool) -> FrResult<Value> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;

    let files: i64 = conn
        .query_row("SELECT count(*) FROM files", [], |r| r.get(0))
        .map_err(|e| FrError::Db(e.to_string()))?;

    let bytes: i64 = conn
        .query_row("SELECT COALESCE(sum(size_bytes),0) FROM files", [], |r| {
            r.get(0)
        })
        .map_err(|e| FrError::Db(e.to_string()))?;

    let hashed: i64 = conn
        .query_row(
            "SELECT count(*) FROM files WHERE sha256 IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .map_err(|e| FrError::Db(e.to_string()))?;

    let duplicate_groups: i64 = conn
        .query_row(
            "SELECT count(DISTINCT sha256) FROM files \
             WHERE sha256 IS NOT NULL AND sha256 IN \
             (SELECT sha256 FROM files WHERE sha256 IS NOT NULL \
              GROUP BY sha256 HAVING count(*) > 1)",
            [],
            |r| r.get(0),
        )
        .map_err(|e| FrError::Db(e.to_string()))?;

    let quarantined_active: i64 = conn
        .query_row(
            "SELECT count(*) FROM quarantine WHERE restored_at IS NULL AND deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .map_err(|e| FrError::Db(e.to_string()))?;

    let described_peek: i64 = conn
        .query_row(
            "SELECT count(*) FROM files WHERE metadata_json IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .map_err(|e| FrError::Db(e.to_string()))?;

    let described_ai: i64 = conn
        .query_row(
            "SELECT count(*) FROM files WHERE ai_description IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .map_err(|e| FrError::Db(e.to_string()))?;

    // by_extension: {ext: {count, bytes}}
    let mut by_extension: HashMap<String, Value> = HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT extension, count(*), COALESCE(sum(size_bytes),0) \
                 FROM files GROUP BY extension",
            )
            .map_err(|e| FrError::Db(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| FrError::Db(e.to_string()))?;
        while let Some(row) = rows.next().map_err(|e| FrError::Db(e.to_string()))? {
            let ext: Option<String> = row.get(0).map_err(|e| FrError::Db(e.to_string()))?;
            let count: i64 = row.get(1).map_err(|e| FrError::Db(e.to_string()))?;
            let ext_bytes: i64 = row.get(2).map_err(|e| FrError::Db(e.to_string()))?;
            let key = ext.unwrap_or_default();
            by_extension.insert(key, json!({"count": count, "bytes": ext_bytes}));
        }
    }

    // by_mime_family: {family: {count, bytes}}
    let mut by_mime_family: HashMap<String, Value> = HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT substr(mime, 1, instr(mime || '/', '/') - 1) as family, \
                 count(*), COALESCE(sum(size_bytes),0) \
                 FROM files WHERE mime IS NOT NULL GROUP BY family",
            )
            .map_err(|e| FrError::Db(e.to_string()))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| FrError::Db(e.to_string()))?;
        while let Some(row) = rows.next().map_err(|e| FrError::Db(e.to_string()))? {
            let family: String = row.get(0).map_err(|e| FrError::Db(e.to_string()))?;
            let count: i64 = row.get(1).map_err(|e| FrError::Db(e.to_string()))?;
            let fam_bytes: i64 = row.get(2).map_err(|e| FrError::Db(e.to_string()))?;
            by_mime_family.insert(family, json!({"count": count, "bytes": fam_bytes}));
        }
    }

    Ok(json!({
        "files": files,
        "bytes": bytes,
        "hashed": hashed,
        "duplicate_groups": duplicate_groups,
        "quarantined_active": quarantined_active,
        "described_peek": described_peek,
        "described_ai": described_ai,
        "by_extension": by_extension,
        "by_mime_family": by_mime_family,
    }))
}
