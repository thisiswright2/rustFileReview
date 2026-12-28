use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct HashReport {
    pub hashed: u64,
    pub skipped_timeout: u64,
    pub elapsed_seconds: f64,
}

pub fn hash_candidates(
    pool: &DbPool,
    min_size_bytes: i64,
    per_file_timeout: Option<Duration>,
) -> FrResult<HashReport> {
    let started = Instant::now();
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;

    let mut stmt = conn.prepare(
        "SELECT path FROM files
         WHERE sha256 IS NULL
           AND size_bytes >= ?1
           AND size_bytes IN (
               SELECT size_bytes FROM files
               WHERE size_bytes >= ?1
               GROUP BY size_bytes HAVING count(*) > 1
           )"
    ).map_err(|e| FrError::Db(e.to_string()))?;

    let paths: Vec<String> = stmt.query_map(rusqlite::params![min_size_bytes], |r| r.get::<_, String>(0))
        .map_err(|e| FrError::Db(e.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| FrError::Db(e.to_string()))?;
    drop(stmt);

    let mut hashed = 0u64;
    let mut skipped_timeout = 0u64;

    for path_s in paths {
        let path = std::path::PathBuf::from(&path_s);
        let digest = if let Some(timeout) = per_file_timeout {
            hash_with_timeout(&path, timeout)
        } else {
            hash_file(&path).ok()
        };
        match digest {
            Some(h) => {
                conn.execute(
                    "UPDATE files SET sha256 = ?1 WHERE path = ?2",
                    rusqlite::params![h, path_s],
                ).map_err(|e| FrError::Db(e.to_string()))?;
                hashed += 1;
            }
            None => { skipped_timeout += 1; }
        }
    }

    Ok(HashReport {
        hashed,
        skipped_timeout,
        elapsed_seconds: started.elapsed().as_secs_f64(),
    })
}

fn hash_file(path: &Path) -> FrResult<String> {
    let f = File::open(path)?;
    let mut rdr = BufReader::with_capacity(1_048_576, f);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 1_048_576];
    loop {
        let n = rdr.read(&mut buf)?;
        if n == 0 { break; }
        hasher.update(&buf[..n]);
    }
    Ok(hex(hasher.finalize().as_slice()))
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes { s.push_str(&format!("{:02x}", b)); }
    s
}

fn hash_with_timeout(path: &Path, timeout: Duration) -> Option<String> {
    let path = path.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(hash_file(&path).ok());
    });
    rx.recv_timeout(timeout).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn only_same_size_files_get_hashed() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        fs::write(root.join("unique.txt"), b"unique content").unwrap();
        fs::write(root.join("dup_a.txt"), b"same bytes!!!").unwrap();
        fs::write(root.join("dup_b.txt"), b"same bytes!!!").unwrap();

        let pool = open_in_memory().unwrap();
        scan(&pool, root, &ScanOptions { gc: true, thread_count: None }).unwrap();

        let rep = hash_candidates(&pool, 0, None).unwrap();
        assert_eq!(rep.hashed, 2);

        let conn = pool.0.get().unwrap();
        let unique_hash: Option<String> = conn.query_row(
            "SELECT sha256 FROM files WHERE name = 'unique.txt'",
            [], |r| r.get(0)
        ).unwrap();
        assert!(unique_hash.is_none(), "unique-sized file should not be hashed");
    }
}
