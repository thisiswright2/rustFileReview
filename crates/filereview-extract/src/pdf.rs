use crate::Extractor;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;

pub struct PdfExtractor;

impl Extractor for PdfExtractor {
    fn name(&self) -> &'static str {
        "pdf"
    }

    fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool {
        mime == Some("application/pdf") || ext == Some("pdf")
    }

    fn extract(&self, path: &Path) -> Result<Value> {
        let doc = match lopdf::Document::load(path) {
            Ok(d) => d,
            Err(e) => {
                return Ok(json!({
                    "extractor": "pdf",
                    "error": format!("{e}")
                }));
            }
        };

        // Metadata from Info dictionary
        let info_dict: Option<lopdf::Dictionary> = (|| {
            let info_ref = doc.trailer.get(b"Info").ok()?;
            let id = info_ref.as_reference().ok()?;
            let obj = doc.get_object(id).ok()?;
            obj.as_dict().ok().cloned()
        })();

        let meta_str = |key: &[u8]| -> Value {
            info_dict
                .as_ref()
                .and_then(|d| d.get(key).ok())
                .and_then(|o| o.as_str().ok())
                .and_then(|b| std::str::from_utf8(b).ok())
                .map(|s| json!(s))
                .unwrap_or(Value::Null)
        };

        let title = meta_str(b"Title");
        let author = meta_str(b"Author");
        let subject = meta_str(b"Subject");
        let creator = meta_str(b"Creator");
        let producer = meta_str(b"Producer");

        let page_count = doc.get_pages().len() as u64;
        let is_encrypted = doc.is_encrypted();

        Ok(json!({
            "extractor": "pdf",
            "title": title,
            "author": author,
            "subject": subject,
            "creator": creator,
            "producer": producer,
            "page_count": page_count,
            "is_encrypted": is_encrypted,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Dictionary, Document, Object, Stream};
    use lopdf::content::{Content, Operation};

    #[test]
    fn reads_tiny_pdf_metadata() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("t.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let resources_id = doc.add_object(Dictionary::new());
        let content = Content { operations: vec![Operation::new("", vec![])] };
        let content_id = doc.add_object(Stream::new(Dictionary::new(), content.encode().unwrap()));
        let page_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            ("MediaBox", Object::Array(vec![0.into(), 0.into(), 612.into(), 792.into()])),
            ("Contents", Object::Reference(content_id)),
            ("Resources", Object::Reference(resources_id)),
        ]));
        doc.objects.insert(
            pages_id,
            Object::Dictionary(Dictionary::from_iter(vec![
                ("Type", Object::Name(b"Pages".to_vec())),
                ("Kids", Object::Array(vec![Object::Reference(page_id)])),
                ("Count", Object::Integer(1)),
            ])),
        );
        let catalog_id = doc.add_object(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Catalog".to_vec())),
            ("Pages", Object::Reference(pages_id)),
        ]));
        let info_id = doc.add_object(Dictionary::from_iter(vec![
            ("Title", Object::string_literal("Tiny")),
            ("Author", Object::string_literal("Test Author")),
        ]));
        doc.trailer.set("Root", catalog_id);
        doc.trailer.set("Info", info_id);
        doc.save(&p).unwrap();

        let v = PdfExtractor.extract(&p).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("pdf"));
        assert_eq!(v["page_count"].as_u64(), Some(1));
        assert_eq!(v["author"].as_str(), Some("Test Author"));
    }
}
