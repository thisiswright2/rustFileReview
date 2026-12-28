use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::model::ScanRoot;
use crate::paths::{is_network_volume, is_readonly_volume, normalize_path};
use crate::safety::{default_excludes, is_excluded};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64()
}

fn is_allowed_location(path: &Path) -> bool {
    let p = path.to_string_lossy();
    let home = std::env::var("HOME").unwrap_or_default();
    (!home.is_empty() && p.starts_with(&home)) || p.starts_with("/Volumes/")
}

pub fn list_scan_roots(pool: &DbPool) -> FrResult<Vec<ScanRoot>> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let mut stmt = conn.prepare(
        "SELECT root, added_at, last_scan_started, last_scan_completed, is_network, is_readonly FROM scan_roots ORDER BY root"
    ).map_err(|e| FrError::Db(e.to_string()))?;
    let rows = stmt.query_map([], |r| {
        let root: String = r.get(0)?;
        Ok(ScanRoot {
            root: PathBuf::from(root),
            added_at: r.get(1)?,
            last_scan_started: r.get(2)?,
            last_scan_completed: r.get(3)?,
            is_network: r.get::<_, i64>(4)? != 0,
            is_readonly: r.get::<_, i64>(5)? != 0,
        })
    }).map_err(|e| FrError::Db(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| FrError::Db(e.to_string()))
}

pub fn add_scan_root(pool: &DbPool, path: &Path) -> FrResult<ScanRoot> {
    let norm = normalize_path(path)?;
    if !is_allowed_location(&norm) {
        return Err(FrError::Safety(format!("path not allowed as scan root: {}", norm.display())));
    }
    let set = default_excludes(Path::new(&std::env::var("HOME").unwrap_or_default()));
    if is_excluded(&norm, &set) {
        return Err(FrError::Safety(format!("path is in exclude list: {}", norm.display())));
    }
    let root = ScanRoot {
        root: norm.clone(),
        added_at: now(),
        last_scan_started: None,
        last_scan_completed: None,
        is_network: is_network_volume(&norm),
        is_readonly: is_readonly_volume(&norm),
    };
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    conn.execute(
        "INSERT OR REPLACE INTO scan_roots(root, added_at, is_network, is_readonly) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![root.root.to_string_lossy(), root.added_at, root.is_network as i64, root.is_readonly as i64],
    ).map_err(|e| FrError::Db(e.to_string()))?;
    Ok(root)
}

pub fn remove_scan_root(pool: &DbPool, path: &Path) -> FrResult<()> {
    let norm = normalize_path(path)?;
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    conn.execute("DELETE FROM scan_roots WHERE root = ?1", rusqlite::params![norm.to_string_lossy()])
        .map_err(|e| FrError::Db(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn home() -> PathBuf {
        PathBuf::from(std::env::var("HOME").unwrap())
    }

    #[test]
    fn add_then_list() {
        let pool = open_in_memory().unwrap();
        let td = tempfile::tempdir_in(home().join("Documents")).unwrap();
        let r = add_scan_root(&pool, td.path()).unwrap();
        assert_eq!(r.root, normalize_path(td.path()).unwrap());
        let list = list_scan_roots(&pool).unwrap();
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn reject_excluded() {
        let pool = open_in_memory().unwrap();
        let r = add_scan_root(&pool, Path::new("/System"));
        assert!(matches!(r, Err(FrError::Safety(_))));
    }

    #[test]
    fn reject_outside_home_and_volumes() {
        let pool = open_in_memory().unwrap();
        let r = add_scan_root(&pool, Path::new("/opt/local/x"));
        assert!(matches!(r, Err(FrError::Safety(_))));
    }

    #[test]
    fn remove_removes() {
        let pool = open_in_memory().unwrap();
        let td = tempfile::tempdir_in(home().join("Documents")).unwrap();
        add_scan_root(&pool, td.path()).unwrap();
        remove_scan_root(&pool, td.path()).unwrap();
        assert!(list_scan_roots(&pool).unwrap().is_empty());
    }
}
