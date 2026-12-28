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
