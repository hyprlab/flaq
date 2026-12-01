//! Playing a video in the app: an MP4 (or QuickTime) with H.264 video, as
//! phones and most tools make them. The `mp4` crate reads the file, Cisco's
//! OpenH264 (h264.rs) decodes the pictures on a thread of their own, from
//! the keyframe before where playback starts, and each picture goes to the
//! window as a BGRA image at its time. The sound plays through audio.rs.
//! Other kinds (HEVC, WebM) open in the computer's own player.

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;

use gpui_kit::RenderImage;
use mp4::{MediaType, Mp4Reader};
use openh264::OpenH264API;
use openh264::decoder::{DecodedYUV, Decoder, DecoderConfig, Flush};
use openh264::formats::YUVSource;

/// The widest a picture is kept: twice the card's width, for sharp screens.
const WIDEST: usize = 800;

/// A video, opened: its bytes and what playing it needs to know.
pub struct Clip {
    bytes: Arc<Vec<u8>>,
    track: u32,
    pub timescale: u32,
    pub count: u32,
    pub seconds: f32,
    pub width: u16,
    pub height: u16,
    head: Vec<u8>,
    /// The samples (from 1) that are keyframes.
    sync: Vec<u32>,
    /// (samples, ticks each), from the file's time-to-sample table.
    deltas: Vec<(u32, u32)>,
}

/// A picture, and when it shows.
pub struct Frame {
    pub at: f32,
    pub image: Arc<RenderImage>,
}

fn annex_b(nal: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&[0, 0, 0, 1]);
    out.extend_from_slice(nal);
}

/// The file's H.264 track; an error says why it won't play here.
pub fn open(bytes: Vec<u8>) -> Result<Clip, String> {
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
    for s in &avc.sequence_parameter_sets {
        annex_b(&s.bytes, &mut head);
    }
    for s in &avc.picture_parameter_sets {
        annex_b(&s.bytes, &mut head);
    }
    let sync = stbl.stss.as_ref().map(|s| s.entries.clone()).unwrap_or_default();
    let deltas = stbl.stts.entries.iter().map(|e| (e.sample_count, e.sample_delta)).collect();
    Ok(Clip {
        track: *id,
        timescale: t.timescale().max(1),
        count: t.sample_count(),
        seconds: t.duration().as_secs_f32(),
        width: t.width(),
        height: t.height(),
        head,
        sync,
        deltas,
        bytes: bytes.clone(),
    })
}

impl Clip {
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

/// A decoded picture as BGRA, no wider than WIDEST: converted from its
/// planes straight to the size kept (BT.601, as H.264 from phones is).
fn picture(yuv: &DecodedYUV<'_>) -> Option<Arc<RenderImage>> {
    let (w, h) = yuv.dimensions();
    let (ys, us, vs) = yuv.strides();
    let (y, u, v) = (yuv.y(), yuv.u(), yuv.v());
    let step = w.div_ceil(WIDEST).max(1);
    let (ow, oh) = (w / step, h / step);
    let mut out = vec![255u8; ow * oh * 4];
    for row in 0..oh {
        let sy = row * step;
        for col in 0..ow {
            let sx = col * step;
            let luma = y[sy * ys + sx] as i32 - 16;
            let cb = u[(sy / 2) * us + sx / 2] as i32 - 128;
            let cr = v[(sy / 2) * vs + sx / 2] as i32 - 128;
            let c = 298 * luma;
            let at = (row * ow + col) * 4;
            out[at] = ((c + 516 * cb + 128) >> 8).clamp(0, 255) as u8;
            out[at + 1] = ((c - 100 * cb - 208 * cr + 128) >> 8).clamp(0, 255) as u8;
            out[at + 2] = ((c + 409 * cr + 128) >> 8).clamp(0, 255) as u8;
        }
    }
    let buffer = image::RgbaImage::from_raw(ow as u32, oh as u32, out)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// The decoder, holding pictures back as B-frames need: a flush after each
/// packet would lose them (the openh264 crate's default).
fn decoder(library: &std::path::Path) -> Option<Decoder> {
    let api = OpenH264API::from_blob_path(library).ok()?;
    Decoder::with_api_config(api, DecoderConfig::new().flush_after_decode(Flush::NoFlush)).ok()
}

/// Decodes from `from` seconds, sending each picture at or after it, until
/// the end or `stop`. `library` is OpenH264's, checked (h264.rs).
pub fn decode(clip: Arc<Clip>, library: PathBuf, from: f32, tx: SyncSender<Frame>, stop: Arc<AtomicBool>) {
    let Some(mut decoder) = decoder(&library) else { return };
    let size = clip.bytes.len() as u64;
    let Ok(mut reader) = Mp4Reader::read_header(Cursor::new(clip.bytes.as_slice()), size) else { return };
    let (key, start) = clip.keyframe_before(from);
    let step = clip.frame_seconds();
    let mut shown = 0u32;
    let send = |yuv: &DecodedYUV<'_>, shown: &mut u32| -> bool {
        let at = start + *shown as f32 * step;
        *shown += 1;
        if at + step < from {
            return true;
        }
        match picture(yuv) {
            Some(image) => tx.send(Frame { at, image }).is_ok(),
            None => true,
        }
    };
    for index in key..=clip.count {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok(Some(sample)) = reader.read_sample(clip.track, index) else { continue };
        let mut packet = if index == key { clip.head.clone() } else { Vec::new() };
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
            && !send(&yuv, &mut shown)
        {
            return;
        }
    }
    if let Ok(rest) = decoder.flush_remaining() {
        for yuv in &rest {
            if stop.load(Ordering::Relaxed) || !send(yuv, &mut shown) {
                return;
            }
        }
    }
}

/// The first picture, as PNG: a video's poster before it plays.
pub fn poster(clip: &Clip, library: &std::path::Path) -> Option<Vec<u8>> {
    let mut decoder = decoder(library)?;
    let size = clip.bytes.len() as u64;
    let mut reader = Mp4Reader::read_header(Cursor::new(clip.bytes.as_slice()), size).ok()?;
    let mut packet = clip.head.clone();
    for index in 1..=clip.count.min(30) {
        let sample = reader.read_sample(clip.track, index).ok()??;
        let mut data = &sample.bytes[..];
        while data.len() > 4 {
            let n = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
            if n > data.len() - 4 {
                break;
            }
            annex_b(&data[4..4 + n], &mut packet);
            data = &data[4 + n..];
        }
        if let Ok(Some(yuv)) = decoder.decode(&packet) {
            let (w, h) = yuv.dimensions();
            let mut rgba = vec![0u8; w * h * 4];
            yuv.write_rgba8(&mut rgba);
            let img = image::RgbaImage::from_raw(w as u32, h as u32, rgba)?;
            let mut out = Vec::new();
            img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
            return Some(out);
        }
        packet.clear();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> Clip {
        Clip {
            bytes: Arc::new(Vec::new()),
            track: 1,
            timescale: 30,
            count: 90,
            seconds: 3.0,
            width: 64,
            height: 36,
            head: Vec::new(),
            sync: vec![1, 31, 61],
            deltas: vec![(90, 1)],
        }
    }

    #[test]
    fn times_and_keyframes() {
        let c = clip();
        assert_eq!(c.sample_at(0.0), (1, 0.0));
        assert_eq!(c.sample_at(1.5).0, 46);
        let (key, at) = c.keyframe_before(1.5);
        assert_eq!(key, 31);
        assert!((at - 1.0).abs() < 1e-4);
        assert_eq!(c.keyframe_before(0.2).0, 1);
    }
}
