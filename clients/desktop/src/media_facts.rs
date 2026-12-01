//! What the app works out about a sound or a video before sending it, so
//! readers see it before downloading it (flaq_core's `uploads::MediaFacts`):
//! a sound's length and waveform; a video's length, size and poster, its
//! first picture. All of it goes in the sealed file entry.

use base64::Engine;
use flaq_core::uploads::{MediaFacts, image_facts, kind_of, mime_of};

/// Bars in a sound's waveform, each a byte.
pub const BARS: usize = 64;

pub async fn of(data: &[u8], name: &str) -> MediaFacts {
    let mime = mime_of(name);
    let ext = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    match kind_of(mime) {
        "audio" => {
            let bytes = data.to_vec();
            tokio::task::spawn_blocking(move || sound(bytes, &ext)).await.unwrap_or_default()
        }
        "video" if crate::video::plays(mime) => {
            let bytes = data.to_vec();
            let Ok(Ok(clip)) = tokio::task::spawn_blocking(move || crate::video::open(bytes)).await else {
                return MediaFacts::default();
            };
            let library = if clip.needs_h264() { crate::h264::library().await.ok() } else { None };
            tokio::task::spawn_blocking(move || film(&clip, library.as_deref())).await.unwrap_or_default()
        }
        _ => MediaFacts::default(),
    }
}

fn sound(bytes: Vec<u8>, ext: &str) -> MediaFacts {
    let Some(pcm) = crate::audio::decode(bytes, ext) else { return MediaFacts::default() };
    let bars: Vec<u8> = pcm.waveform(BARS).iter().map(|h| (h * 255.0) as u8).collect();
    MediaFacts {
        duration: Some(pcm.seconds() as f64),
        waveform: Some(base64::engine::general_purpose::STANDARD.encode(bars)),
        ..MediaFacts::default()
    }
}

fn film(clip: &crate::video::Clip, library: Option<&std::path::Path>) -> MediaFacts {
    let (width, height, thumb) = match crate::video::poster(clip, library) {
        Some(png) => image_facts(&png),
        None => (Some(clip.width as i64), Some(clip.height as i64), None),
    };
    MediaFacts { width, height, thumb, duration: Some(clip.seconds as f64), waveform: None }
}

/// A file entry's waveform, back to bars from 0 to 1.
pub fn bars(entry: &flaq_core::models::FileEntry) -> Option<Vec<f32>> {
    let raw = base64::engine::general_purpose::STANDARD.decode(entry.waveform.as_deref()?).ok()?;
    Some(raw.into_iter().map(|b| (b as f32 / 255.0).max(0.06)).collect())
}
