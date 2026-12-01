//! Playing a video in the app, as Discord does, the same on Linux and
//! Windows: an MP4 or QuickTime file with H.264 (video_mp4.rs, through
//! Cisco's OpenH264, h264.rs), or a WebM or Matroska file with VP8, VP9 or AV1
//! (video_webm.rs: libvpx's decoders built in, flaq-vpx, and rav1d, av1.rs).
//! Each is decoded on a thread of its own from the keyframe before where
//! playback starts, and each picture goes to the window as a BGRA image at
//! its time. The sound plays through audio.rs. Anything else (HEVC, which
//! the sender's app converts when it can, convert.rs) opens in the
//! computer's own player.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::SyncSender;

use gpui_kit::RenderImage;

use crate::{video_mp4, video_webm};

/// The widest a picture is kept: twice the card's width, for sharp screens.
const WIDEST: usize = 800;

/// A video, opened: what playing it needs to know.
pub struct Clip {
    pub seconds: f32,
    pub width: u16,
    pub height: u16,
    track: Track,
}

enum Track {
    Mp4(video_mp4::Track),
    Webm(video_webm::Track),
}

/// A picture, and when it shows.
pub struct Frame {
    pub at: f32,
    pub image: Arc<RenderImage>,
}

/// A decoded picture's 8-bit 4:2:0 planes, whichever decoder made it.
pub struct Planes<'a> {
    pub width: usize,
    pub height: usize,
    pub y: &'a [u8],
    pub u: &'a [u8],
    pub v: &'a [u8],
    pub strides: [usize; 3],
}

/// Whether a file of this type may play here: what it holds is known only
/// once it is open, and one that won't play opens in the computer's player.
pub fn plays(mime: &str) -> bool {
    matches!(mime, "video/mp4" | "video/quicktime" | "video/webm" | "video/x-matroska")
}

/// The file's picture track; an error says why it won't play here.
pub fn open(bytes: Vec<u8>) -> Result<Clip, String> {
    if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        let (track, seconds, width, height) = video_webm::open(bytes)?;
        return Ok(Clip { seconds, width, height, track: Track::Webm(track) });
    }
    let (track, seconds, width, height) = video_mp4::open(bytes)?;
    Ok(Clip { seconds, width, height, track: Track::Mp4(track) })
}

impl Clip {
    /// Whether playing it needs OpenH264, which is fetched once (h264.rs).
    pub fn needs_h264(&self) -> bool {
        matches!(self.track, Track::Mp4(_))
    }
}

/// Decodes from `from` seconds, sending each picture at or after it, until
/// the end or `stop`. `library` is OpenH264's, for H.264.
pub fn decode(clip: Arc<Clip>, library: Option<PathBuf>, from: f32, tx: SyncSender<Frame>, stop: Arc<AtomicBool>) {
    let mut send = |at: f32, planes: &Planes<'_>| match picture(planes) {
        Some(image) => tx.send(Frame { at, image }).is_ok(),
        None => true,
    };
    match (&clip.track, library) {
        (Track::Mp4(t), Some(library)) => video_mp4::decode(t, &library, from, &stop, &mut send),
        (Track::Webm(t), _) => video_webm::decode(t, from, &stop, &mut send),
        (Track::Mp4(_), None) => {}
    }
}

/// The first picture, as PNG: a video's poster before it plays.
pub fn poster(clip: &Clip, library: Option<&Path>) -> Option<Vec<u8>> {
    let mut out = None;
    let mut keep = |_: f32, planes: &Planes<'_>| {
        out = png(planes);
        false
    };
    match (&clip.track, library) {
        (Track::Mp4(t), Some(library)) => video_mp4::decode(t, library, 0.0, &AtomicBool::new(false), &mut keep),
        (Track::Webm(t), _) => video_webm::decode(t, 0.0, &AtomicBool::new(false), &mut keep),
        (Track::Mp4(_), None) => {}
    }
    out
}

/// Planes to RGBA at `step`: every step-th pixel (BT.601, as phones and
/// encoders use for video this size), as `(width, height, pixels)`.
fn rgba(p: &Planes<'_>, step: usize, alpha: u8) -> (usize, usize, Vec<u8>) {
    let (ow, oh) = (p.width / step, p.height / step);
    let mut out = vec![alpha; ow * oh * 4];
    let [ys, us, vs] = p.strides;
    for row in 0..oh {
        let sy = row * step;
        for col in 0..ow {
            let sx = col * step;
            let luma = p.y[sy * ys + sx] as i32 - 16;
            let cb = p.u[(sy / 2) * us + sx / 2] as i32 - 128;
            let cr = p.v[(sy / 2) * vs + sx / 2] as i32 - 128;
            let c = 298 * luma;
            let at = (row * ow + col) * 4;
            out[at] = ((c + 516 * cb + 128) >> 8).clamp(0, 255) as u8;
            out[at + 1] = ((c - 100 * cb - 208 * cr + 128) >> 8).clamp(0, 255) as u8;
            out[at + 2] = ((c + 409 * cr + 128) >> 8).clamp(0, 255) as u8;
        }
    }
    (ow, oh, out)
}

/// A picture for the window: BGRA (GPUI's order), no wider than WIDEST.
fn picture(p: &Planes<'_>) -> Option<Arc<RenderImage>> {
    let (w, h, out) = rgba(p, p.width.div_ceil(WIDEST).max(1), 255);
    let buffer = image::RgbaImage::from_raw(w as u32, h as u32, out)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// A picture at full size as PNG, in RGBA order.
fn png(p: &Planes<'_>) -> Option<Vec<u8>> {
    let (w, h, mut px) = rgba(p, 1, 255);
    for pixel in px.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let img = image::RgbaImage::from_raw(w as u32, h as u32, px)?;
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_planes_become_grey_pixels() {
        let (y, uv) = (vec![126u8; 16], vec![128u8; 4]);
        let p = Planes { width: 4, height: 4, y: &y, u: &uv, v: &uv, strides: [4, 2, 2] };
        let (w, h, px) = rgba(&p, 2, 255);
        assert_eq!((w, h, px.len()), (2, 2, 16));
        assert!(px.chunks(4).all(|c| c[0] == c[1] && c[1] == c[2] && c[3] == 255 && c[0].abs_diff(128) < 2));
    }
}
