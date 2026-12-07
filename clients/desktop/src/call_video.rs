//! Cameras in a call: yours, captured with nokhwa (V4L2 on Linux, Media
//! Foundation on Windows) and sent at up to 720p and 30 frames a second;
//! and everyone's pictures, made small enough for their tiles. With
//! FLAQ_TEST_CAMERA set, a moving test pattern is a camera too, for trying
//! calls on a machine without one; set to a picture's path, that picture.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::prelude::{I420Buffer, VideoBuffer, VideoFormatType, VideoFrame, VideoRotation};
use livekit::webrtc::video_source::native::NativeVideoSource;
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{
    ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType, Resolution,
};

pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;
const FPS: u32 = 30;
/// A picture on screen is at most this wide: a tile is never wider.
pub const SHOWN: u32 = 960;
const TEST_PATTERN: &str = "Test pattern";

/// A picture for the screen: BGRA, as GPUI draws it.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// The newest picture of each camera, by user id, with a count that says
/// when it changed; the screen takes each once.
#[derive(Clone, Default)]
pub struct Pictures(Arc<Mutex<HashMap<i64, Newest>>>);

/// How many pictures a camera has had, and its newest not yet shown.
type Newest = (u64, Option<Picture>);

impl Pictures {
    pub fn put(&self, user_id: i64, picture: Picture) {
        let mut all = self.0.lock().unwrap();
        let entry = all.entry(user_id).or_insert((0, None));
        *entry = (entry.0 + 1, Some(picture));
    }

    pub fn remove(&self, user_id: i64) {
        self.0.lock().unwrap().remove(&user_id);
    }

    /// Pictures newer than `seen` (user id -> count), taken.
    pub fn take_new(&self, seen: &mut HashMap<i64, u64>) -> Vec<(i64, Picture)> {
        let mut all = self.0.lock().unwrap();
        seen.retain(|id, _| all.contains_key(id));
        let mut out = Vec::new();
        for (id, (count, picture)) in all.iter_mut() {
            if seen.get(id) != Some(count)
                && let Some(p) = picture.take()
            {
                seen.insert(*id, *count);
                out.push((*id, p));
            }
        }
        out
    }

    pub fn ids(&self) -> Vec<i64> {
        self.0.lock().unwrap().keys().copied().collect()
    }
}

/// A frame at most `widest` across, for the screen.
pub fn picture_of(buffer: &dyn VideoBuffer, widest: u32) -> Picture {
    let (w, h) = (buffer.width() & !1, buffer.height() & !1);
    // libyuv's "ARGB" is B, G, R, A in memory: what GPUI draws.
    let mut full = vec![0u8; (w * h * 4) as usize];
    buffer.to_argb(VideoFormatType::ARGB, &mut full, w * 4, w as i32, h as i32);
    if w <= widest {
        return Picture { width: w, height: h, bgra: full };
    }
    // to_argb only converts; the scaling is I420's.
    let mut i420 = I420Buffer::new(w, h);
    let (sy, su, sv) = i420.strides();
    let (y, u, v) = i420.data_mut();
    yuv_helper::argb_to_i420(&full, w * 4, y, sy, u, su, v, sv, w as i32, h as i32);
    let (width, height) = (widest & !1, ((h as u64 * widest as u64 / w as u64) as u32).max(2) & !1);
    let small = i420.scale(width as i32, height as i32);
    let (sy, su, sv) = small.strides();
    let (y, u, v) = small.data();
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    yuv_helper::i420_to_argb(y, sy, u, su, v, sv, &mut bgra, width * 4, width as i32, height as i32);
    Picture { width, height, bgra }
}

/// The cameras on this computer, by name, for App settings.
pub fn camera_names() -> Vec<String> {
    let mut names: Vec<String> =
        nokhwa::query(ApiBackend::Auto).map(|all| all.iter().map(|c| c.human_name()).collect()).unwrap_or_default();
    if std::env::var_os("FLAQ_TEST_CAMERA").is_some() {
        names.push(TEST_PATTERN.to_owned());
    }
    names
}

/// A camera, sending to `source` (when in a call) and showing itself in
/// `pictures` as `me`, until dropped.
pub struct Camera {
    stop: Arc<AtomicBool>,
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Camera {
    pub fn start(name: &str, source: Option<NativeVideoSource>, pictures: Pictures, me: i64) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (name, halt) = (name.to_owned(), stop.clone());
        std::thread::Builder::new()
            .name("flaq-camera".into())
            .spawn(move || {
                let mut background = crate::camera_background::Effect::default();
                let mut send = |frame: I420Buffer, n: u64| {
                    let frame = background.apply(frame);
                    if n.is_multiple_of(2) {
                        pictures.put(me, picture_of(&frame, SHOWN));
                    }
                    if let Some(source) = &source {
                        let mut video = VideoFrame::new(VideoRotation::VideoRotation0, frame);
                        video.timestamp_us = 0;
                        source.capture_frame(&video);
                    }
                };
                if name == TEST_PATTERN {
                    match std::env::var("FLAQ_TEST_CAMERA").ok().and_then(|p| image::open(p).ok()) {
                        Some(still) => test_picture(&still.to_rgb8(), &halt, &mut send),
                        None => test_pattern(&halt, &mut send),
                    }
                } else if let Err(err) = capture(&name, &halt, &mut send) {
                    eprintln!("flaq: camera: {err}");
                }
                pictures.remove(me);
            })
            .expect("the camera's thread starts");
        Self { stop }
    }
}

fn capture(name: &str, stop: &AtomicBool, send: &mut dyn FnMut(I420Buffer, u64)) -> Result<(), nokhwa::NokhwaError> {
    let found = nokhwa::query(ApiBackend::Auto)?;
    let index = found
        .iter()
        .find(|c| c.human_name() == name)
        .or_else(|| found.first())
        .map(|c| c.index().clone())
        .unwrap_or(CameraIndex::Index(0));
    let wanted = CameraFormat::new(Resolution::new(WIDTH, HEIGHT), FrameFormat::MJPEG, FPS);
    let mut camera =
        nokhwa::Camera::new(index, RequestedFormat::new::<RgbFormat>(RequestedFormatType::Closest(wanted)))?;
    camera.open_stream()?;
    let mut n = 0u64;
    while !stop.load(Ordering::Relaxed) {
        let frame = camera.frame()?;
        let res = frame.resolution();
        if let Some(i420) = to_i420(frame.buffer(), frame.source_frame_format(), res.width_x, res.height_y) {
            send(i420, n);
            n += 1;
        }
    }
    camera.stop_stream()
}

/// A camera's frame as I420, whatever it came as.
fn to_i420(data: &[u8], format: FrameFormat, width: u32, height: u32) -> Option<I420Buffer> {
    let (w, h) = (width & !1, height & !1);
    let mut out = I420Buffer::new(w, h);
    let (sy, su, sv) = out.strides();
    let (y, u, v) = out.data_mut();
    match format {
        FrameFormat::MJPEG => {
            let rgba = image::load_from_memory_with_format(data, image::ImageFormat::Jpeg).ok()?.to_rgba8();
            let stride = rgba.width() * 4;
            // libyuv's "ABGR" is R, G, B, A in memory.
            yuv_helper::abgr_to_i420(&rgba, stride, y, sy, u, su, v, sv, w as i32, h as i32);
        }
        FrameFormat::NV12 => {
            let (plane_y, plane_uv) = data.split_at((width * height) as usize);
            yuv_helper::nv12_to_i420(plane_y, width, plane_uv, width, y, sy, u, su, v, sv, w as i32, h as i32);
        }
        FrameFormat::YUYV => yuyv_to_i420(data, width, (y, sy), (u, su), (v, sv), (w, h)),
        FrameFormat::RAWRGB | FrameFormat::RAWBGR | FrameFormat::GRAY => {
            let rgba = expand(data, format, width, height)?;
            yuv_helper::abgr_to_i420(&rgba, width * 4, y, sy, u, su, v, sv, w as i32, h as i32);
        }
    }
    Some(out)
}

/// Packed 4:2:2 (Y U Y V) to planar 4:2:0, taking every other row's colour.
fn yuyv_to_i420(
    data: &[u8],
    width: u32,
    y: (&mut [u8], u32),
    u: (&mut [u8], u32),
    v: (&mut [u8], u32),
    (w, h): (u32, u32),
) {
    let src = (width * 2) as usize;
    for row in 0..h as usize {
        let line = &data[row * src..row * src + (w as usize) * 2];
        for (x, px) in line.as_chunks::<4>().0.iter().enumerate() {
            y.0[row * y.1 as usize + x * 2] = px[0];
            y.0[row * y.1 as usize + x * 2 + 1] = px[2];
            if row % 2 == 0 {
                u.0[(row / 2) * u.1 as usize + x] = px[1];
                v.0[(row / 2) * v.1 as usize + x] = px[3];
            }
        }
    }
}

fn expand(data: &[u8], format: FrameFormat, width: u32, height: u32) -> Option<Vec<u8>> {
    let pixels = (width * height) as usize;
    let mut out = Vec::with_capacity(pixels * 4);
    match format {
        FrameFormat::GRAY => data.get(..pixels)?.iter().for_each(|g| out.extend([*g, *g, *g, 255])),
        FrameFormat::RAWBGR => {
            data.get(..pixels * 3)?.as_chunks::<3>().0.iter().for_each(|p| out.extend([p[2], p[1], p[0], 255]))
        }
        _ => data.get(..pixels * 3)?.as_chunks::<3>().0.iter().for_each(|p| out.extend([p[0], p[1], p[2], 255])),
    }
    Some(out)
}

/// FLAQ_TEST_CAMERA set to a picture: that picture, thirty times a second.
fn test_picture(still: &image::RgbImage, stop: &AtomicBool, send: &mut dyn FnMut(I420Buffer, u64)) {
    let frame = crate::camera_pictures::to_i420(still, WIDTH, HEIGHT);
    let (mut n, start) = (0u64, Instant::now());
    while !stop.load(Ordering::Relaxed) {
        let mut copy = I420Buffer::new(WIDTH, HEIGHT);
        let (dy, du, dv) = copy.data_mut();
        let (y, u, v) = frame.data();
        dy.copy_from_slice(y);
        du.copy_from_slice(u);
        dv.copy_from_slice(v);
        send(copy, n);
        n += 1;
        let next = start + Duration::from_millis(n * 1000 / FPS as u64);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
}

/// Colour bars that slide along, 640 by 360, thirty times a second.
fn test_pattern(stop: &AtomicBool, send: &mut dyn FnMut(I420Buffer, u64)) {
    const BARS: [[u8; 3]; 6] =
        [[235, 128, 128], [210, 16, 146], [170, 166, 16], [145, 54, 34], [106, 202, 222], [81, 90, 240]];
    let (w, h) = (640u32, 360u32);
    let start = Instant::now();
    let mut n = 0u64;
    while !stop.load(Ordering::Relaxed) {
        let mut frame = I420Buffer::new(w, h);
        let (sy, su, sv) = frame.strides();
        let (y, u, v) = frame.data_mut();
        let shift = (n * 4) as u32;
        for row in 0..h {
            for x in 0..w {
                let bar = BARS[(((x + shift) % w) * 6 / w) as usize];
                y[(row * sy + x) as usize] = bar[0];
                if row % 2 == 0 && x % 2 == 0 {
                    u[(row / 2 * su + x / 2) as usize] = bar[1];
                    v[(row / 2 * sv + x / 2) as usize] = bar[2];
                }
            }
        }
        send(frame, n);
        n += 1;
        let next = start + Duration::from_millis(n * 1000 / FPS as u64);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
}
