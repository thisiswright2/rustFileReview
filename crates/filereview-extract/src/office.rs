use crate::Extractor;
use anyhow::Result;
use quick_xml::events::Event;
use quick_xml::Reader;
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;

pub struct OfficeExtractor;

const OFFICE_EXTENSIONS: &[&str] = &["docx", "pptx", "pages", "key", "numbers"];

fn ext_of(path: &Path) -> Option<&str> {
    path.extension().and_then(|e| e.to_str())
}

/// Determine the logical format string from the file extension.
fn format_for_ext(ext: &str) -> &'static str {
    match ext {
        "docx" => "docx",
        "pptx" => "pptx",
        "pages" => "iwork-pages",
        "key" => "iwork-key",
        "numbers" => "iwork-numbers",
        _ => "office",
    }
}

/// Metadata extracted from `docProps/core.xml`.
#[derive(Default)]
struct CoreMeta {
    title: Option<String>,
    author: Option<String>,
    last_modified_by: Option<String>,
    revision: Option<String>,
    subject: Option<String>,
    created: Option<String>,
    modified: Option<String>,
}

/// Parse `docProps/core.xml` bytes and extract standard Dublin Core / OPC metadata fields.
fn parse_core_xml(xml_bytes: &[u8]) -> CoreMeta {
    let mut meta = CoreMeta::default();

    // Convert bytes to str for the slice reader; fall back gracefully on encoding errors.
    let xml_str = match std::str::from_utf8(xml_bytes) {
        Ok(s) => s,
        Err(_) => return meta,
    };

    let mut reader = Reader::from_str(xml_str);
    reader.config_mut().trim_text(true);

    // We track which field the current open tag belongs to.
    #[derive(Debug, PartialEq, Eq, Clone, Copy)]
    enum Field {
        Title,
        Creator,
        LastModifiedBy,
        Revision,
        Subject,
        Created,
        Modified,
        Other,
    }

    let mut current = Field::Other;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = e.local_name();
                let local_str = std::str::from_utf8(local.as_ref()).unwrap_or("");
                current = match local_str {
                    "title" => Field::Title,
                    "creator" => Field::Creator,
                    "lastModifiedBy" => Field::LastModifiedBy,
                    "revision" => Field::Revision,
                    "subject" => Field::Subject,
                    "created" => Field::Created,
                    "modified" => Field::Modified,
                    _ => Field::Other,
                };
            }
            Ok(Event::Text(e)) => {
                let text = e.unescape().ok().map(|s| s.into_owned());
                if let Some(t) = text {
                    if !t.is_empty() {
                        match current {
                            Field::Title => meta.title = Some(t),
                            Field::Creator => meta.author = Some(t),
                            Field::LastModifiedBy => meta.last_modified_by = Some(t),
                            Field::Revision => meta.revision = Some(t),
                            Field::Subject => meta.subject = Some(t),
                            Field::Created => meta.created = Some(t),
                            Field::Modified => meta.modified = Some(t),
                            Field::Other => {}
                        }
                    }
                }
                current = Field::Other;
            }
            Ok(Event::End(_)) => {
                current = Field::Other;
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    meta
}

impl Extractor for OfficeExtractor {
    fn name(&self) -> &'static str {
        "office"
    }

    fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool {
        if let Some(m) = mime {
            if m.starts_with("application/vnd.openxmlformats-officedocument.wordprocessingml")
                || m.starts_with(
                    "application/vnd.openxmlformats-officedocument.presentationml",
                )
                || m.starts_with("application/vnd.apple.iwork")
            {
                return true;
            }
        }
        ext.map(|e| OFFICE_EXTENSIONS.contains(&e))
            .unwrap_or(false)
    }

    fn extract(&self, path: &Path) -> Result<Value> {
        let ext = ext_of(path).unwrap_or("").to_ascii_lowercase();
        let format = format_for_ext(&ext);

        // Open the file as a ZIP archive.
        let file = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(e) => {
                return Ok(json!({
                    "extractor": "office",
                    "error": format!("cannot open file: {e}"),
                }));
            }
        };

        let mut zip = match zip::ZipArchive::new(file) {
            Ok(z) => z,
            Err(e) => {
                return Ok(json!({
                    "extractor": "office",
                    "error": format!("not a valid zip/office file: {e}"),
                }));
            }
        };

        // iWork files: defer detailed metadata parsing for v1.
        if matches!(ext.as_str(), "pages" | "key" | "numbers") {
            return Ok(json!({
                "extractor": "office",
                "format": format,
                "note": "iwork metadata parsing deferred",
            }));
        }

        // docx / pptx: read docProps/core.xml.
        let core_xml_bytes = match zip.by_name("docProps/core.xml") {
            Ok(mut entry) => {
                let mut buf = Vec::new();
                if let Err(e) = entry.read_to_end(&mut buf) {
                    return Ok(json!({
                        "extractor": "office",
                        "error": format!("failed to read core.xml: {e}"),
                    }));
                }
                buf
            }
            Err(_) => {
                // No core.xml — return minimal result.
                return Ok(json!({
                    "extractor": "office",
                    "format": format,
                    "title": null,
                    "author": null,
                    "last_modified_by": null,
                    "revision": null,
                    "subject": null,
                    "created": null,
                    "modified": null,
                }));
            }
        };

        let m = parse_core_xml(&core_xml_bytes);

        Ok(json!({
            "extractor": "office",
            "format": format,
            "title": m.title,
            "author": m.author,
            "last_modified_by": m.last_modified_by,
            "revision": m.revision,
            "subject": m.subject,
            "created": m.created,
            "modified": m.modified,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_minimal_docx_metadata() {
        use std::io::Write;
        use zip::write::{SimpleFileOptions, ZipWriter};

        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("t.docx");
        let f = std::fs::File::create(&p).unwrap();
        let mut zw = ZipWriter::new(f);
        let opts = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);

        let core_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties
  xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties"
  xmlns:dc="http://purl.org/dc/elements/1.1/"
  xmlns:dcterms="http://purl.org/dc/terms/">
  <dc:title>Tiny Doc</dc:title>
  <dc:creator>Test Author</dc:creator>
  <cp:lastModifiedBy>Test Editor</cp:lastModifiedBy>
  <cp:revision>3</cp:revision>
</cp:coreProperties>
"#;
        zw.start_file("docProps/core.xml", opts).unwrap();
        zw.write_all(core_xml.as_bytes()).unwrap();
        zw.finish().unwrap();

        let v = OfficeExtractor.extract(&p).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("office"));
        assert_eq!(v["title"].as_str(), Some("Tiny Doc"));
        assert_eq!(v["author"].as_str(), Some("Test Author"));
        assert_eq!(v["last_modified_by"].as_str(), Some("Test Editor"));
    }

    #[test]
    fn reads_minimal_pptx_metadata() {
        use std::io::Write;
        use zip::write::{SimpleFileOptions, ZipWriter};

        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("t.pptx");
        let f = std::fs::File::create(&p).unwrap();
        let mut zw = ZipWriter::new(f);
        let opts = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);

        let core_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties
  xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties"
  xmlns:dc="http://purl.org/dc/elements/1.1/"
  xmlns:dcterms="http://purl.org/dc/terms/">
  <dc:title>Slide Deck</dc:title>
  <dc:creator>Presenter</dc:creator>
  <dc:subject>Q1 Review</dc:subject>
  <dcterms:created>2024-01-15T10:00:00Z</dcterms:created>
</cp:coreProperties>
"#;
        zw.start_file("docProps/core.xml", opts).unwrap();
        zw.write_all(core_xml.as_bytes()).unwrap();
        zw.finish().unwrap();

        let v = OfficeExtractor.extract(&p).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("office"));
        assert_eq!(v["format"].as_str(), Some("pptx"));
        assert_eq!(v["title"].as_str(), Some("Slide Deck"));
        assert_eq!(v["author"].as_str(), Some("Presenter"));
        assert_eq!(v["subject"].as_str(), Some("Q1 Review"));
        assert_eq!(v["created"].as_str(), Some("2024-01-15T10:00:00Z"));
    }

    #[test]
    fn degrades_on_non_zip_file() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("bad.docx");
        std::fs::write(&p, b"this is not a zip").unwrap();

        let v = OfficeExtractor.extract(&p).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("office"));
        assert!(v["error"].is_string());
    }

    #[test]
    fn iwork_returns_deferred_note() {
        use std::io::Write;
        use zip::write::{SimpleFileOptions, ZipWriter};

        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("doc.pages");
        let f = std::fs::File::create(&p).unwrap();
        let mut zw = ZipWriter::new(f);
        let opts = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zw.start_file("preview.jpg", opts).unwrap();
        zw.write_all(b"\xff\xd8\xff").unwrap();
        zw.finish().unwrap();

        let v = OfficeExtractor.extract(&p).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("office"));
        assert_eq!(v["format"].as_str(), Some("iwork-pages"));
        assert!(v["note"].is_string());
    }

    #[test]
    fn mime_matches_docx_mime() {
        assert!(OfficeExtractor.mime_matches(
            Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
            None
        ));
        assert!(OfficeExtractor.mime_matches(
            Some("application/vnd.openxmlformats-officedocument.presentationml.presentation"),
            None
        ));
        assert!(OfficeExtractor.mime_matches(
            Some("application/vnd.apple.iwork"),
            None
        ));
        assert!(!OfficeExtractor.mime_matches(Some("application/pdf"), None));
    }

    #[test]
    fn mime_matches_office_extensions() {
        for ext in &["docx", "pptx", "pages", "key", "numbers"] {
            assert!(OfficeExtractor.mime_matches(None, Some(ext)), "failed for {ext}");
        }
        assert!(!OfficeExtractor.mime_matches(None, Some("doc")));
        assert!(!OfficeExtractor.mime_matches(None, Some("xlsx")));
    }
}
