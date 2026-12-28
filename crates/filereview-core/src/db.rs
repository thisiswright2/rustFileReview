use crate::error::{FrError, FrResult};
use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::OpenFlags;
use std::path::Path;

pub struct DbPool(pub Pool<SqliteConnectionManager>);

const MIGRATION_0001: &str = include_str!("../migrations/0001_init.sql");

fn init_conn(conn: &mut rusqlite::Connection) -> FrResult<()> {
    conn.pragma_update(None, "journal_mode", "WAL").map_err(|e| FrError::Db(e.to_string()))?;
    conn.pragma_update(None, "foreign_keys", "ON").map_err(|e| FrError::Db(e.to_string()))?;
    conn.execute_batch(MIGRATION_0001).map_err(|e| FrError::Db(e.to_string()))?;
    Ok(())
}

pub fn open(path: &Path) -> FrResult<DbPool> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let manager = SqliteConnectionManager::file(path)
        .with_flags(OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_URI);
    let pool = Pool::builder().max_size(8).build(manager).map_err(|e| FrError::Db(e.to_string()))?;
    let mut conn = pool.get().map_err(|e| FrError::Db(e.to_string()))?;
    init_conn(&mut conn)?;
    Ok(DbPool(pool))
}

pub fn open_in_memory() -> FrResult<DbPool> {
    let manager = SqliteConnectionManager::memory();
    let pool = Pool::builder().max_size(1).build(manager).map_err(|e| FrError::Db(e.to_string()))?;
    let mut conn = pool.get().map_err(|e| FrError::Db(e.to_string()))?;
    init_conn(&mut conn)?;
    Ok(DbPool(pool))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_create_tables() {
        let pool = open_in_memory().unwrap();
        let conn = pool.0.get().unwrap();
        let count: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('files','scan_roots','quarantine','delete_tokens','schema_version')",
            [], |r| r.get(0)
        ).unwrap();
        assert_eq!(count, 5);
    }

    #[test]
    fn schema_version_recorded() {
        let pool = open_in_memory().unwrap();
        let conn = pool.0.get().unwrap();
        let v: i64 = conn.query_row(
            "SELECT version FROM schema_version", [], |r| r.get(0)
        ).unwrap();
        assert_eq!(v, 1);
    }

    #[test]
    fn open_twice_idempotent() {
        let td = tempfile::tempdir().unwrap();
        let path = td.path().join("fr.db");
        drop(open(&path).unwrap());
        let pool = open(&path).unwrap();
        let conn = pool.0.get().unwrap();
        let v: i64 = conn.query_row("SELECT version FROM schema_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 1);
    }
}
