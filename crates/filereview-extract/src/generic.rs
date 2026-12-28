use crate::Extractor;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;

pub struct GenericExtractor;

impl Extractor for GenericExtractor {
    fn name(&self) -> &'static str { "generic" }
    fn mime_matches(&self, _mime: Option<&str>, _ext: Option<&str>) -> bool { true }
    fn extract(&self, _path: &Path) -> Result<Value> {
        Ok(json!({ "extractor": "generic", "note": "no deep metadata" }))
    }
}
