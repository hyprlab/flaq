//! An MP4 or QuickTime file's H.264 pictures (video.rs): the `mp4` crate
//! reads the file, Cisco's OpenH264 (h264.rs) decodes them.

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mp4::{MediaType, Mp4Reader};
use openh264::OpenH264API;
use openh264::decoder::{DecodedYUV, Decoder, DecoderConfig, Flush};
use openh264::formats::YUVSource;

use crate::video::Planes;

pub struct Track {
    bytes: Arc<Vec<u8>>,
    id: u32,
    timescale: u32,
    count: u32,
    seconds: f32,
    head: Vec<u8>,
    /// The samples (from 1) that are keyframes.
    sync: Vec<u32>,
    /// (samples, ticks each), from the file's time-to-sample table.
    deltas: Vec<(u32, u32)>,
}

fn annex_b(nal: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&[0, 0, 0, 1]);
    out.extend_from_slice(nal);
}

/// The H.264 track, its length and size.
pub fn open(bytes: Vec<u8>) -> Result<(Track, f32, u16, u16), String> {
    let size = bytes.len() as u64;
    let bytes = Arc::new(bytes);
    let reader = Mp4Reader::read_header(Cursor::new(bytes.as_slice()), size).map_err(|e| e.to_string())?;
    let (id, t) = reader
        .tracks()
        .iter()
        .find(|(_, t)| t.media_type().ok() == Some(MediaType::H264))
        .ok_or_else(|| tr!("This video isn't H.264, so it opens in your video player."))?;
    let stbl = &t.trak.mdia.minf.stbl;
    let avc = &stbl.stsd.avc1.as_ref().ok_or_else(|| tr!("This video isn't H.264."))?.avcc;
    let mut head = Vec::new();
    for s in avc.sequence_parameter_sets.iter().chain(&avc.picture_parameter_sets) {
        annex_b(&s.bytes, &mut head);
    }
    let seconds = t.duration().as_secs_f32();
    let track = Track {
        id: *id,
        timescale: t.timescale().max(1),
        count: t.sample_count(),
        seconds,
        head,
        sync: stbl.stss.as_ref().map(|s| s.entries.clone()).unwrap_or_default(),
        deltas: stbl.stts.entries.iter().map(|e| (e.sample_count, e.sample_delta)).collect(),
        bytes: bytes.clone(),
    };
    Ok((track, seconds, t.width(), t.height()))
}

impl Track {
    /// The sample (from 1) showing at `seconds`, and when it starts.
    fn sample_at(&self, seconds: f32) -> (u32, f32) {
        let want = (seconds.max(0.0) * self.timescale as f32) as u64;
        let (mut sample, mut ticks) = (1u32, 0u64);
        for (count, delta) in &self.deltas {
            let span = *count as u64 * *delta as u64;
            if ticks + span > want && *delta > 0 {
                let n = ((want - ticks) / *delta as u64) as u32;
                return (sample + n, (ticks + n as u64 * *delta as u64) as f32 / self.timescale as f32);
            }
            (sample, ticks) = (sample + count, ticks + span);
        }
        (self.count.max(1), ticks as f32 / self.timescale as f32)
    }

    /// The keyframe at or before `seconds`, and its time.
    fn keyframe_before(&self, seconds: f32) -> (u32, f32) {
        let (sample, _) = self.sample_at(seconds);
        let key = self.sync.iter().rev().find(|s| **s <= sample).copied().unwrap_or(1);
        let mut ticks = 0u64;
        let mut left = key - 1;
        for (count, delta) in &self.deltas {
            let n = left.min(*count);
            ticks += n as u64 * *delta as u64;
            left -= n;
        }
        (key, ticks as f32 / self.timescale as f32)
    }

    fn frame_seconds(&self) -> f32 {
        if self.count == 0 { 1.0 / 30.0 } else { self.seconds / self.count as f32 }
    }
}

fn planes<'a>(yuv: &'a DecodedYUV<'a>) -> Planes<'a> {
    let ((width, height), (ys, us, vs)) = (yuv.dimensions(), yuv.strides());
    Planes { width, height, y: yuv.y(), u: yuv.u(), v: yuv.v(), strides: [ys, us, vs] }
}

/// The decoder, holding pictures back as B-frames need: a flush after each
/// packet would lose them (the openh264 crate's default).
fn decoder(library: &Path) -> Option<Decoder> {
    let api = OpenH264API::from_blob_path(library).ok()?;
    Decoder::with_api_config(api, DecoderConfig::new().flush_after_decode(Flush::NoFlush)).ok()
}

/// Each picture from `from` seconds to `emit`, until it says stop.
pub fn decode(t: &Track, library: &Path, from: f32, stop: &AtomicBool, emit: &mut dyn FnMut(f32, &Planes<'_>) -> bool) {
    let Some(mut decoder) = decoder(library) else { return };
    let size = t.bytes.len() as u64;
    let Ok(mut reader) = Mp4Reader::read_header(Cursor::new(t.bytes.as_slice()), size) else { return };
    let (key, start) = t.keyframe_before(from);
    let step = t.frame_seconds();
    let mut shown = 0u32;
    let mut send = |yuv: &DecodedYUV<'_>| -> bool {
        let at = start + shown as f32 * step;
        shown += 1;
        at + step < from || emit(at, &planes(yuv))
    };
    for index in key..=t.count {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok(Some(sample)) = reader.read_sample(t.id, index) else { continue };
        let mut packet = if index == key { t.head.clone() } else { Vec::new() };
        let mut data = &sample.bytes[..];
        while data.len() > 4 {
            let n = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
            if n > data.len() - 4 {
                break;
            }
            annex_b(&data[4..4 + n], &mut packet);
            data = &data[4 + n..];
        }
        if let Ok(Some(yuv)) = decoder.decode(&packet)
            && !send(&yuv)
        {
            return;
        }
    }
    if let Ok(rest) = decoder.flush_remaining() {
        for yuv in &rest {
            if stop.load(Ordering::Relaxed) || !send(yuv) {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Track {
        Track {
            bytes: Arc::new(Vec::new()),
            id: 1,
            timescale: 30,
            count: 90,
            seconds: 3.0,
            head: Vec::new(),
            sync: vec![1, 31, 61],
            deltas: vec![(90, 1)],
        }
    }

    #[test]
    fn times_and_keyframes() {
        let t = track();
        assert_eq!(t.sample_at(0.0), (1, 0.0));
        assert_eq!(t.sample_at(1.5).0, 46);
        let (key, at) = t.keyframe_before(1.5);
        assert_eq!(key, 31);
        assert!((at - 1.0).abs() < 1e-4);
        assert_eq!(t.keyframe_before(0.2).0, 1);
    }
}
