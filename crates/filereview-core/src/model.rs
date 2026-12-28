use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanRoot {
    pub root: PathBuf,
    pub added_at: f64,
    pub last_scan_started: Option<f64>,
    pub last_scan_completed: Option<f64>,
    pub is_network: bool,
    pub is_readonly: bool,
}

#[derive(Debug, Clone)]
pub struct FileRow {
    pub path: PathBuf,
    pub parent_dir: PathBuf,
    pub name: String,
    pub extension: Option<String>,
    pub mime: Option<String>,
    pub size_bytes: i64,
    pub created: f64,
    pub modified: f64,
    pub accessed: f64,
    pub owner_uid: Option<i64>,
    pub owner_name: Option<String>,
    pub sha256: Option<String>,
    pub metadata_json: Option<String>,
    pub ai_description: Option<String>,
    pub last_scanned: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Verdict {
    Keep,
    Delete,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopyVerdict {
    pub path: PathBuf,
    pub modified: f64,
    pub created: f64,
    pub verdict: Verdict,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub sha256: String,
    pub size_bytes: i64,
    pub copy_count: usize,
    pub copies: Vec<CopyVerdict>,
}
