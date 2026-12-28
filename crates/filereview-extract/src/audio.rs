use crate::Extractor;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;

pub struct AudioExtractor;

impl Extractor for AudioExtractor {
    fn name(&self) -> &'static str {
        "audio"
    }

    fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool {
        mime.is_some_and(|m| m.starts_with("audio/"))
            || ext.is_some_and(|e| {
                matches!(e, "mp3" | "m4a" | "flac" | "ogg" | "wav" | "aac" | "opus")
            })
    }

    fn extract(&self, path: &Path) -> Result<Value> {
        Ok(extract_audio(path))
    }
}

fn extract_audio(path: &Path) -> Value {
    use lofty::file::{AudioFile, TaggedFileExt};
    use lofty::probe::Probe;

    let tagged = match Probe::open(path).and_then(|p| p.read()) {
        Ok(t) => t,
        Err(e) => {
            return json!({
                "extractor": "audio",
                "error": e.to_string(),
            })
        }
    };

    let props = tagged.properties();
    let duration_seconds: Value = json!(props.duration().as_secs_f64());
    let bitrate_kbps: Value = props
        .audio_bitrate()
        .map(|b| json!(b))
        .unwrap_or(Value::Null);
    let sample_rate_hz: Value = props
        .sample_rate()
        .map(|s| json!(s))
        .unwrap_or(Value::Null);
    let channels: Value = props
        .channels()
        .map(|c| json!(c))
        .unwrap_or(Value::Null);

    // Try primary tag, fall back to first tag.
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());

    let (artist, album, title, track_number, year, genre) = match tag {
        Some(t) => {
            use lofty::prelude::Accessor;
            let artist: Value = t
                .artist()
                .as_deref()
                .map(|s| json!(s))
                .unwrap_or(Value::Null);
            let album: Value = t
                .album()
                .as_deref()
                .map(|s| json!(s))
                .unwrap_or(Value::Null);
            let title: Value = t
                .title()
                .as_deref()
                .map(|s| json!(s))
                .unwrap_or(Value::Null);
            let track_number: Value = t.track().map(|n| json!(n)).unwrap_or(Value::Null);
            let year: Value = t.year().map(|y| json!(y)).unwrap_or(Value::Null);
            let genre: Value = t
                .genre()
                .as_deref()
                .map(|s| json!(s))
                .unwrap_or(Value::Null);
            (artist, album, title, track_number, year, genre)
        }
        None => (
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
            Value::Null,
        ),
    };

    json!({
        "extractor": "audio",
        "artist": artist,
        "album": album,
        "title": title,
        "track_number": track_number,
        "year": year,
        "genre": genre,
        "duration_seconds": duration_seconds,
        "bitrate_kbps": bitrate_kbps,
        "sample_rate_hz": sample_rate_hz,
        "channels": channels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tiny_mp3_metadata() {
        let bytes = include_bytes!("../tests/fixtures/tiny.mp3");
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("t.mp3");
        std::fs::write(&p, bytes).unwrap();
        let v = AudioExtractor.extract(&p).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("audio"));
        // Duration ~1.0 (allow 0.5-1.5 for encoder slack)
        let dur = v["duration_seconds"].as_f64().unwrap();
        assert!(dur > 0.5 && dur < 1.5, "expected ~1.0s got {}", dur);
    }
}
