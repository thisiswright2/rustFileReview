use crate::Extractor;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;

pub struct ImageExtractor;

impl Extractor for ImageExtractor {
    fn name(&self) -> &'static str {
        "image"
    }

    fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool {
        mime.is_some_and(|m| m.starts_with("image/"))
            || ext.is_some_and(|e| {
                matches!(
                    e,
                    "jpg" | "jpeg" | "png" | "heic" | "tif" | "tiff" | "gif" | "bmp" | "webp"
                )
            })
    }

    fn extract(&self, path: &Path) -> Result<Value> {
        // Dimensions (best-effort)
        let dims = image::image_dimensions(path).ok();
        let width: Value = dims.map(|(w, _)| json!(w)).unwrap_or(Value::Null);
        let height: Value = dims.map(|(_, h)| json!(h)).unwrap_or(Value::Null);

        // EXIF (best-effort)
        let exif_val: Value = match read_exif(path) {
            Some(obj) => obj,
            None => Value::Null,
        };

        Ok(json!({
            "extractor": "image",
            "width": width,
            "height": height,
            "exif": exif_val,
        }))
    }
}

fn read_exif(path: &Path) -> Option<Value> {
    use exif::{Reader, Tag};
    use std::fs::File;
    use std::io::BufReader;

    let file = File::open(path).ok()?;
    let exif = Reader::new()
        .read_from_container(&mut BufReader::new(file))
        .ok()?;

    let mut obj = serde_json::Map::new();

    for field in exif.fields() {
        let key = match field.tag {
            Tag::Make => "Make",
            Tag::Model => "Model",
            Tag::LensModel => "LensModel",
            Tag::PhotographicSensitivity => "ISO",
            Tag::ExposureTime => "ExposureTime",
            Tag::FNumber => "FNumber",
            Tag::FocalLength => "FocalLength",
            Tag::GPSLatitude => "GPSLatitude",
            Tag::GPSLatitudeRef => "GPSLatitudeRef",
            Tag::GPSLongitude => "GPSLongitude",
            Tag::GPSLongitudeRef => "GPSLongitudeRef",
            Tag::DateTimeOriginal => "DateTimeOriginal",
            _ => continue,
        };
        obj.insert(key.to_string(), json!(field.display_value().to_string()));
    }

    if obj.is_empty() {
        None
    } else {
        Some(Value::Object(obj))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, RgbImage};

    #[test]
    fn reads_dimensions_from_tiny_jpeg() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("tiny.jpg");
        let img = RgbImage::from_fn(2, 2, |_, _| image::Rgb([128, 64, 200]));
        img.save_with_format(&p, ImageFormat::Jpeg).unwrap();
        let v = ImageExtractor.extract(&p).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("image"));
        assert_eq!(v["width"].as_u64(), Some(2));
        assert_eq!(v["height"].as_u64(), Some(2));
    }
}
