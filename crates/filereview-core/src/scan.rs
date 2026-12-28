use crate::error::{FrError, FrResult};
use crate::model::FileRow;
use rusqlite::Connection;
use std::path::Path;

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
