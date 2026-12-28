use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::model::FileRow;
use crate::safety::validate_select_where;
use std::path::PathBuf;

pub fn query(pool: &DbPool, where_sql: &str, limit: i64) -> FrResult<Vec<FileRow>> {
    validate_select_where(where_sql)?;
    let sql = format!(
        "SELECT path, parent_dir, name, extension, mime, size_bytes, created, modified, accessed, owner_uid, owner_name, sha256, metadata_json, ai_description, last_scanned FROM files WHERE {where_sql} LIMIT ?1"
    );
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let mut stmt = conn.prepare(&sql).map_err(|e| FrError::Db(e.to_string()))?;
    let rows = stmt.query_map(rusqlite::params![limit], |r| {
        Ok(FileRow {
            path: PathBuf::from(r.get::<_, String>(0)?),
            parent_dir: PathBuf::from(r.get::<_, String>(1)?),
            name: r.get(2)?,
            extension: r.get(3)?,
            mime: r.get(4)?,
            size_bytes: r.get(5)?,
            created: r.get(6)?,
            modified: r.get(7)?,
            accessed: r.get(8)?,
            owner_uid: r.get(9)?,
            owner_name: r.get(10)?,
            sha256: r.get(11)?,
            metadata_json: r.get(12)?,
            ai_description: r.get(13)?,
            last_scanned: r.get(14)?,
        })
    }).map_err(|e| FrError::Db(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| FrError::Db(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn filter_by_extension() {
        let td = tempfile::tempdir().unwrap();
        fs::write(td.path().join("a.pdf"), b"a").unwrap();
        fs::write(td.path().join("b.txt"), b"b").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        let rows = query(&pool, "extension = 'pdf'", 10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "a.pdf");
    }

    #[test]
    fn rejects_dangerous_where() {
        let pool = open_in_memory().unwrap();
        assert!(query(&pool, "1=1; DROP TABLE files", 1).is_err());
    }
}
