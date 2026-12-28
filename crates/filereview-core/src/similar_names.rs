use crate::db::DbPool;
use crate::error::FrResult;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

type SimilarGroupKey = (String, Option<String>);
type FileInfo = (PathBuf, i64, f64);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimilarGroup {
    pub normalized_stem: String,
    pub extension: Option<String>,
    pub files: Vec<(PathBuf, i64, f64)>,
}

fn stem_norm_regex() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?i)(\s*\(\d+\)|_v\d+|_final|_FINAL|_copy|_backup|_draft|-\d{4}-\d{2}-\d{2}|_\d{8}|\bcopy of\b|\bcopy\b)"
        ).unwrap()
    })
}

pub fn normalize_stem(name: &str) -> (String, Option<String>) {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), Some(e.to_lowercase())),
        _ => (name.to_string(), None),
    };
    let norm = stem_norm_regex().replace_all(&stem, "").to_string();
    let compact = norm.split_whitespace().collect::<Vec<_>>().join(" ").trim().to_lowercase();
    (compact, ext)
}

pub fn find_similar_names(pool: &DbPool, root: Option<&Path>) -> FrResult<Vec<SimilarGroup>> {
    let conn = pool.0.get().map_err(|e| crate::error::FrError::Db(e.to_string()))?;
    let (sql, params): (&str, Vec<String>) = match root {
        Some(r) => (
            "SELECT name, extension, path, size_bytes, modified FROM files WHERE path LIKE ?1",
            vec![format!("{}%", r.to_string_lossy())],
        ),
        None => ("SELECT name, extension, path, size_bytes, modified FROM files", vec![]),
    };
    let mut stmt = conn.prepare(sql).map_err(|e| crate::error::FrError::Db(e.to_string()))?;
    let mut rows = stmt.query(rusqlite::params_from_iter(params))
        .map_err(|e| crate::error::FrError::Db(e.to_string()))?;
    let mut buckets: BTreeMap<SimilarGroupKey, Vec<FileInfo>> = BTreeMap::new();
    while let Some(r) = rows.next().map_err(|e| crate::error::FrError::Db(e.to_string()))? {
        let name: String = r.get(0).unwrap();
        let ext: Option<String> = r.get(1).unwrap();
        let path: String = r.get(2).unwrap();
        let size: i64 = r.get(3).unwrap();
        let modified: f64 = r.get(4).unwrap();
        let (stem, ext_from_name) = normalize_stem(&name);
        let effective_ext = ext.or(ext_from_name);
        buckets.entry((stem, effective_ext))
            .or_default()
            .push((PathBuf::from(path), size, modified));
    }
    let out = buckets.into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|((stem, ext), files)| SimilarGroup { normalized_stem: stem, extension: ext, files })
        .collect();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn clusters_versioned_names() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        fs::write(root.join("report.pdf"), b"a").unwrap();
        fs::write(root.join("report (1).pdf"), b"b").unwrap();
        fs::write(root.join("report_final.pdf"), b"c").unwrap();
        fs::write(root.join("unrelated.pdf"), b"d").unwrap();

        let pool = open_in_memory().unwrap();
        scan(&pool, root, &ScanOptions { gc: true, thread_count: None }).unwrap();

        let groups = find_similar_names(&pool, None).unwrap();
        let g = groups.iter().find(|g| g.normalized_stem == "report").expect("report cluster");
        assert_eq!(g.files.len(), 3);
        assert!(!groups.iter().any(|g| g.normalized_stem == "unrelated" && g.files.len() > 1));
    }

    #[test]
    fn normalize_examples() {
        assert_eq!(normalize_stem("report (1).pdf"), ("report".into(), Some("pdf".into())));
        assert_eq!(normalize_stem("report_final.pdf"), ("report".into(), Some("pdf".into())));
        assert_eq!(normalize_stem("Photo-2024-01-02.jpg"), ("photo".into(), Some("jpg".into())));
    }
}
