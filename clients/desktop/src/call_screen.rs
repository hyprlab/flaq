//! Go Live's capture: a screen or a window through WebRTC's own desktop
//! capturer (Windows Graphics Capture or DXGI on Windows, X11 or, on
//! Wayland, the desktop portal's picker with PipeWire on Linux), each frame
//! made I420 at the chosen size and sent about as often as chosen.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use livekit::webrtc::desktop_capturer::{
    CaptureSource, DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions, DesktopFrame,
};
use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::prelude::{I420Buffer, VideoFrame, VideoRotation};
use livekit::webrtc::video_source::native::NativeVideoSource;

use crate::call_video::{Picture, Pictures, picture_of};

/// What to share: a screen or a window from the list, or whatever the
/// desktop's own picker is told (Wayland).
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Screen(u64),
    Window(u64),
    Portal,
}

/// On Wayland the desktop chooses what is shared, in its own picker.
pub fn portal_only() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|w| !w.is_empty())
}

/// WebRTC's X11 capturer talks to the X server through Xlib, whose own
/// handler ends the process on any error (a window gone while listed, a
/// desktop without a window manager's atoms); these are let pass instead.
#[cfg(target_os = "linux")]
fn tolerate_x_errors() {
    use x11_dl::xlib::{Display, XErrorEvent, Xlib};
    unsafe extern "C" fn pass(_: *mut Display, _: *mut XErrorEvent) -> std::ffi::c_int {
        0
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if let Ok(xlib) = Xlib::open() {
            // SAFETY: Xlib keeps the handler for the process; `pass` never fails.
            unsafe { (xlib.XSetErrorHandler)(Some(pass)) };
            // Kept for good: the handler lives in the library it came from.
            Box::leak(Box::new(xlib));
        }
    });
}

#[cfg(not(target_os = "linux"))]
fn tolerate_x_errors() {}

fn options(kind: DesktopCaptureSourceType) -> DesktopCapturerOptions {
    tolerate_x_errors();
    let mut options = DesktopCapturerOptions::new(kind);
    options.set_include_cursor(true);
    options
}

/// A screen or window that can be shared, with a small picture of it.
pub struct Source {
    pub pick: Pick,
    pub title: String,
    pub thumbnail: Option<Picture>,
}

/// The screens, or the windows, and what each looks like now.
pub fn sources(screens: bool) -> Vec<Source> {
    let kind = if screens { DesktopCaptureSourceType::Screen } else { DesktopCaptureSourceType::Window };
    let Some(capturer) = DesktopCapturer::new(options(kind)) else { return Vec::new() };
    capturer
        .get_source_list()
        .into_iter()
        .enumerate()
        .map(|(n, source)| {
            let title = if screens { tr!("Screen {n}", n = n + 1) } else { source.title() };
            let pick = if screens { Pick::Screen(source.id()) } else { Pick::Window(source.id()) };
            Source { thumbnail: snapshot(kind, source), pick, title }
        })
        .filter(|s| !s.title.is_empty())
        .collect()
}

/// One frame of a source, small.
fn snapshot(kind: DesktopCaptureSourceType, source: CaptureSource) -> Option<Picture> {
    let mut capturer = DesktopCapturer::new(options(kind))?;
    let got: Arc<Mutex<Option<Picture>>> = Arc::default();
    let into = got.clone();
    capturer.start_capture(Some(source), move |frame| {
        if let Ok(frame) = frame
            && let Some(i420) = to_i420(&frame, (frame.width() as u32, frame.height() as u32))
        {
            *into.lock().unwrap() = Some(picture_of(&i420, 320));
        }
    });
    for _ in 0..10 {
        capturer.capture_frame();
        if let Some(p) = got.lock().unwrap().take() {
            return Some(p);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    None
}

/// A frame (BGRA) as I420, scaled to fit within `most`, keeping its shape.
fn to_i420(frame: &DesktopFrame, most: (u32, u32)) -> Option<I420Buffer> {
    let (w, h) = (frame.width() as u32 & !1, frame.height() as u32 & !1);
    if w == 0 || h == 0 {
        return None;
    }
    let mut full = I420Buffer::new(w, h);
    let (sy, su, sv) = full.strides();
    let (y, u, v) = full.data_mut();
    // libyuv's "ARGB" is B, G, R, A in memory: what the capturer gives.
    yuv_helper::argb_to_i420(frame.data(), frame.stride(), y, sy, u, su, v, sv, w as i32, h as i32);
    let scale = (most.0 as f32 / w as f32).min(most.1 as f32 / h as f32).min(1.);
    if scale >= 1. {
        return Some(full);
    }
    let (sw, sh) = (((w as f32 * scale) as i32) & !1, ((h as f32 * scale) as i32) & !1);
    Some(full.scale(sw.max(2), sh.max(2)))
}

/// A stream going out, until dropped.
pub struct Share {
    stop: Arc<AtomicBool>,
}

impl Drop for Share {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Share {
    /// Shares `pick` within `most` pixels at `fps`, into `source`, showing a
    /// picture of it now and then as `shown_as` (your stream's tile).
    pub fn start(
        pick: Pick,
        most: (u32, u32),
        fps: u32,
        source: NativeVideoSource,
        pictures: Pictures,
        shown_as: i64,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let halt = stop.clone();
        std::thread::Builder::new()
            .name("flaq-go-live".into())
            .spawn(move || run(pick, most, fps, source, pictures, shown_as, halt))
            .expect("the stream's thread starts");
        Self { stop }
    }
}

fn run(
    pick: Pick,
    most: (u32, u32),
    fps: u32,
    source: NativeVideoSource,
    pictures: Pictures,
    shown_as: i64,
    stop: Arc<AtomicBool>,
) {
    let kind = match pick {
        Pick::Screen(_) => DesktopCaptureSourceType::Screen,
        Pick::Window(_) => DesktopCaptureSourceType::Window,
        #[cfg(target_os = "linux")]
        Pick::Portal => DesktopCaptureSourceType::Generic,
        #[cfg(not(target_os = "linux"))]
        Pick::Portal => DesktopCaptureSourceType::Screen,
    };
    let Some(mut capturer) = DesktopCapturer::new(options(kind)) else { return };
    let wanted = match pick {
        Pick::Screen(id) | Pick::Window(id) => capturer.get_source_list().into_iter().find(|s| s.id() == id),
        Pick::Portal => None,
    };
    let frames = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (count, shown) = (frames.clone(), pictures.clone());
    capturer.start_capture(wanted, move |frame| {
        let Ok(frame) = frame else { return };
        let Some(i420) = to_i420(&frame, most) else { return };
        let n = count.fetch_add(1, Ordering::Relaxed);
        if n.is_multiple_of(15) {
            shown.put(shown_as, picture_of(&i420, crate::call_video::SHOWN));
        }
        source.capture_frame(&VideoFrame::new(VideoRotation::VideoRotation0, i420));
    });
    let gap = Duration::from_millis(1000 / fps.max(1) as u64);
    let mut next = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        capturer.capture_frame();
        next += gap;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    pictures.remove(shown_as);
}
