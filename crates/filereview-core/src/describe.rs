use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use std::path::Path;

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
