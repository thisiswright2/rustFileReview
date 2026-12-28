use crate::Extractor;
use anyhow::Result;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::Path;

pub struct TextExtractor;

const TEXT_EXTENSIONS: &[&str] = &[
    "txt","md","csv","log","json","yaml","yml","toml","xml","html","htm",
    "rs","py","js","ts","tsx","jsx","go","java","c","h","cpp","hpp","sh","swift","rb"
];

impl Extractor for TextExtractor {
    fn name(&self) -> &'static str { "text" }
    fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool {
        if mime.map(|m| m.starts_with("text/")).unwrap_or(false) { return true; }
        ext.map(|e| TEXT_EXTENSIONS.contains(&e)).unwrap_or(false)
    }
    fn extract(&self, path: &Path) -> Result<Value> {
        let f = std::fs::File::open(path)?;
        let mut rdr = BufReader::new(f);
        let mut first_1k = Vec::with_capacity(1024);
        let mut lines: u64 = 0;
        loop {
            let mut buf = String::new();
            let n = rdr.read_line(&mut buf)?;
            if n == 0 { break; }
            if first_1k.len() < 1024 {
                let take = (1024 - first_1k.len()).min(buf.len());
                first_1k.extend_from_slice(&buf.as_bytes()[..take]);
            }
            lines += 1;
        }
        Ok(json!({
            "extractor": "text",
            "line_count": lines,
            "first_1kb_utf8": String::from_utf8_lossy(&first_1k).into_owned()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn counts_lines_and_captures_head() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("x.txt");
        fs::write(&p, "a\nb\nc\n").unwrap();
        let v = TextExtractor.extract(&p).unwrap();
        assert_eq!(v["line_count"].as_u64(), Some(3));
        assert_eq!(v["first_1kb_utf8"].as_str(), Some("a\nb\nc\n"));
    }
}
