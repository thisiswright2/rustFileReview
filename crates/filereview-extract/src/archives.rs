use crate::Extractor;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;

pub struct ArchiveExtractor;

const ARCHIVE_EXTENSIONS: &[&str] = &["zip", "tar", "gz", "tgz"];

impl Extractor for ArchiveExtractor {
    fn name(&self) -> &'static str {
        "archive"
    }

    fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool {
        if let Some(m) = mime {
            if matches!(
                m,
                "application/zip" | "application/x-tar" | "application/gzip"
            ) {
                return true;
            }
        }
        if let Some(e) = ext {
            if ARCHIVE_EXTENSIONS.contains(&e) {
                return true;
            }
            // Handle compound extension "tar.gz"
            if e == "tar.gz" {
                return true;
            }
        }
        false
    }

    fn extract(&self, path: &Path) -> Result<Value> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        // Also check for "tar.gz" compound extension
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase();

        let format = if ext == "zip" {
            "zip"
        } else if ext == "tar" {
            "tar"
        } else if ext == "gz" || ext == "tgz" || file_name.ends_with(".tar.gz") {
            "targz"
        } else {
            // Default: try zip
            "zip"
        };

        match format {
            "zip" => extract_zip(path),
            "tar" => extract_tar(path),
            "targz" => extract_targz(path),
            _ => extract_zip(path),
        }
    }
}

fn extract_zip(path: &Path) -> Result<Value> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) => {
            return Ok(json!({
                "extractor": "archive",
                "error": format!("{e}")
            }));
        }
    };

    let mut archive = match zip::ZipArchive::new(file) {
        Ok(a) => a,
        Err(e) => {
            return Ok(json!({
                "extractor": "archive",
                "error": format!("{e}")
            }));
        }
    };

    let entry_count = archive.len();
    let mut uncompressed_size: u64 = 0;
    let mut compressed_size: u64 = 0;
    let mut is_encrypted = false;

    for i in 0..entry_count {
        match archive.by_index(i) {
            Ok(entry) => {
                uncompressed_size += entry.size();
                compressed_size += entry.compressed_size();
                if entry.encrypted() {
                    is_encrypted = true;
                }
            }
            Err(e) => {
                return Ok(json!({
                    "extractor": "archive",
                    "error": format!("entry {i}: {e}")
                }));
            }
        }
    }

    Ok(json!({
        "extractor": "archive",
        "format": "zip",
        "entry_count": entry_count as u64,
        "uncompressed_size": uncompressed_size,
        "compressed_size": compressed_size,
        "is_encrypted": is_encrypted,
    }))
}

fn extract_tar(path: &Path) -> Result<Value> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) => {
            return Ok(json!({
                "extractor": "archive",
                "error": format!("{e}")
            }));
        }
    };

    let mut archive = tar::Archive::new(file);
    let mut entry_count: u64 = 0;
    let mut uncompressed_size: u64 = 0;

    match archive.entries() {
        Ok(entries) => {
            for entry_result in entries {
                match entry_result {
                    Ok(entry) => {
                        entry_count += 1;
                        uncompressed_size += entry.header().size().unwrap_or(0);
                    }
                    Err(e) => {
                        return Ok(json!({
                            "extractor": "archive",
                            "error": format!("entry read error: {e}")
                        }));
                    }
                }
            }
        }
        Err(e) => {
            return Ok(json!({
                "extractor": "archive",
                "error": format!("{e}")
            }));
        }
    }

    Ok(json!({
        "extractor": "archive",
        "format": "tar",
        "entry_count": entry_count,
        "uncompressed_size": uncompressed_size,
        "compressed_size": uncompressed_size,
        "is_encrypted": false,
    }))
}

fn extract_targz(path: &Path) -> Result<Value> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) => {
            return Ok(json!({
                "extractor": "archive",
                "error": format!("{e}")
            }));
        }
    };

    let compressed_size = match std::fs::metadata(path) {
        Ok(m) => m.len(),
        Err(e) => {
            return Ok(json!({
                "extractor": "archive",
                "error": format!("metadata: {e}")
            }));
        }
    };

    let decoder = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    let mut entry_count: u64 = 0;
    let mut uncompressed_size: u64 = 0;

    match archive.entries() {
        Ok(entries) => {
            for entry_result in entries {
                match entry_result {
                    Ok(entry) => {
                        entry_count += 1;
                        uncompressed_size += entry.header().size().unwrap_or(0);
                    }
                    Err(e) => {
                        return Ok(json!({
                            "extractor": "archive",
                            "error": format!("entry read error: {e}")
                        }));
                    }
                }
            }
        }
        Err(e) => {
            return Ok(json!({
                "extractor": "archive",
                "error": format!("{e}")
            }));
        }
    }

    Ok(json!({
        "extractor": "archive",
        "format": "targz",
        "entry_count": entry_count,
        "uncompressed_size": uncompressed_size,
        "compressed_size": compressed_size,
        "is_encrypted": false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tiny_zip_entry_count() {
        use std::io::Write;
        use zip::write::{SimpleFileOptions, ZipWriter};

        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("t.zip");
        let f = std::fs::File::create(&p).unwrap();
        let mut zw = ZipWriter::new(f);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zw.start_file("a.txt", opts).unwrap();
        zw.write_all(b"hello").unwrap();
        zw.start_file("b.txt", opts).unwrap();
        zw.write_all(b"world!!").unwrap();
        zw.finish().unwrap();

        let v = ArchiveExtractor.extract(&p).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("archive"));
        assert_eq!(v["format"].as_str(), Some("zip"));
        assert_eq!(v["entry_count"].as_u64(), Some(2));
        assert_eq!(v["uncompressed_size"].as_u64(), Some(12)); // 5 + 7
        assert_eq!(v["is_encrypted"].as_bool(), Some(false));
    }

    #[test]
    fn mime_matches_zip_ext() {
        assert!(ArchiveExtractor.mime_matches(None, Some("zip")));
        assert!(ArchiveExtractor.mime_matches(None, Some("tar")));
        assert!(ArchiveExtractor.mime_matches(None, Some("gz")));
        assert!(ArchiveExtractor.mime_matches(None, Some("tgz")));
        assert!(!ArchiveExtractor.mime_matches(None, Some("pdf")));
    }

    #[test]
    fn mime_matches_archive_mimes() {
        assert!(ArchiveExtractor.mime_matches(Some("application/zip"), None));
        assert!(ArchiveExtractor.mime_matches(Some("application/x-tar"), None));
        assert!(ArchiveExtractor.mime_matches(Some("application/gzip"), None));
        assert!(!ArchiveExtractor.mime_matches(Some("application/pdf"), None));
    }
}
