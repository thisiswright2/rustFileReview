use anyhow::Result;
use serde_json::Value;
use std::path::Path;

pub mod archives;
pub mod audio;
pub mod excel;
pub mod generic;
pub mod images;
pub mod office;
pub mod pdf;
pub mod text;
pub mod video;

pub trait Extractor {
    fn name(&self) -> &'static str;
    fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool;
    fn extract(&self, path: &Path) -> Result<Value>;
}

fn all_extractors() -> Vec<Box<dyn Extractor>> {
    vec![
        Box::new(images::ImageExtractor),
        Box::new(audio::AudioExtractor),
        Box::new(video::VideoExtractor),
        Box::new(pdf::PdfExtractor),
        Box::new(excel::ExcelExtractor),
        Box::new(office::OfficeExtractor),
        Box::new(archives::ArchiveExtractor),
        Box::new(text::TextExtractor),
        Box::new(generic::GenericExtractor),
    ]
}

pub fn extract_peek(path: &Path, mime: Option<&str>, ext: Option<&str>) -> Result<Value> {
    for ex in all_extractors() {
        if ex.mime_matches(mime, ext) {
            return ex.extract(path);
        }
    }
    Ok(serde_json::json!({ "extractor": "none" }))
}

pub fn extract_ai_snippet(path: &Path, cap_bytes: usize) -> Result<Value> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut buf = vec![0u8; cap_bytes];
    let n = f.read(&mut buf)?;
    buf.truncate(n);
    let is_text = infer::get_from_path(path).ok().flatten()
        .map(|k| k.mime_type().starts_with("text"))
        .unwrap_or_else(|| std::str::from_utf8(&buf).is_ok());
    if is_text {
        Ok(serde_json::json!({ "snippet_text": String::from_utf8_lossy(&buf).into_owned() }))
    } else {
        use base64::Engine;
        Ok(serde_json::json!({
            "snippet_b64": base64::engine::general_purpose::STANDARD.encode(&buf)
        }))
    }
}
