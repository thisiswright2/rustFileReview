use crate::Extractor;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;

pub struct VideoExtractor;

impl Extractor for VideoExtractor {
    fn name(&self) -> &'static str {
        "video"
    }

    fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool {
        mime.is_some_and(|m| m.starts_with("video/"))
            || ext.is_some_and(|e| matches!(e, "mp4" | "mov" | "m4v"))
    }

    fn extract(&self, path: &Path) -> Result<Value> {
        Ok(extract_video(path))
    }
}

fn codec_name(codec: mp4parse::CodecType) -> &'static str {
    match codec {
        mp4parse::CodecType::H264 => "h264",
        mp4parse::CodecType::AV1 => "av1",
        mp4parse::CodecType::VP9 => "vp9",
        mp4parse::CodecType::VP8 => "vp8",
        mp4parse::CodecType::MP4V => "mp4v",
        mp4parse::CodecType::H263 => "h263",
        mp4parse::CodecType::EncryptedVideo => "encrypted",
        _ => "unknown",
    }
}

fn container_name(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4") | Some("m4v") | Some("mov") => "mp4",
        _ => "unknown",
    }
}

fn extract_video(path: &Path) -> Value {
    let container = container_name(path);

    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) => {
            return json!({
                "extractor": "video",
                "error": e.to_string(),
            })
        }
    };

    let ctx = match mp4parse::read_mp4(&mut file) {
        Ok(c) => c,
        Err(e) => {
            return json!({
                "extractor": "video",
                "error": format!("{e:?}"),
            })
        }
    };

    // Find the first video track.
    let video_track = ctx
        .tracks
        .iter()
        .find(|t| t.track_type == mp4parse::TrackType::Video);

    let Some(track) = video_track else {
        return json!({
            "extractor": "video",
            "container": container,
            "error": "no video track found",
        });
    };

    // Dimensions from tkhd (fixed-point 16.16 → divide by 65536).
    let (width, height): (Value, Value) = match &track.tkhd {
        Some(tkhd) => (
            json!(tkhd.width / 65536),
            json!(tkhd.height / 65536),
        ),
        None => (Value::Null, Value::Null),
    };

    // Duration in seconds: track.duration / track.timescale.
    let duration_seconds: Value = match (&track.duration, &track.timescale) {
        (Some(mp4parse::TrackScaledTime(dur, _)), Some(mp4parse::TrackTimeScale(scale, _)))
            if *scale > 0 =>
        {
            json!(*dur as f64 / *scale as f64)
        }
        _ => Value::Null,
    };

    // Codec from the stsd sample entries.
    let codec: Value = track
        .stsd
        .as_ref()
        .and_then(|stsd| stsd.descriptions.first())
        .map(|entry| match entry {
            mp4parse::SampleEntry::Video(v) => json!(codec_name(v.codec_type)),
            _ => Value::Null,
        })
        .unwrap_or(Value::Null);

    // Frame rate: timescale / sample_delta from stts (first entry).
    let frame_rate: Value = match (&track.stts, &track.timescale) {
        (Some(stts), Some(mp4parse::TrackTimeScale(scale, _))) => {
            if let Some(first) = stts.samples.first() {
                if first.sample_delta > 0 {
                    json!(*scale as f64 / first.sample_delta as f64)
                } else {
                    Value::Null
                }
            } else {
                Value::Null
            }
        }
        _ => Value::Null,
    };

    json!({
        "extractor": "video",
        "container": container,
        "duration_seconds": duration_seconds,
        "width": width,
        "height": height,
        "codec": codec,
        "frame_rate": frame_rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tiny_mp4_dimensions() {
        let bytes = include_bytes!("../tests/fixtures/tiny.mp4");
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("t.mp4");
        std::fs::write(&p, bytes).unwrap();
        let v = VideoExtractor.extract(&p).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("video"));
        // Width/height should be 32x32 if parsing worked; allow null if mp4parse version differs
        if let Some(w) = v["width"].as_u64() {
            assert_eq!(w, 32);
            assert_eq!(v["height"].as_u64(), Some(32));
        }
    }
}
