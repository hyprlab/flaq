//! The pictures a camera background can be: the app's own, made here as
//! soft gradients so they cost nothing to ship, and one of yours, kept in
//! the config folder at the camera's size.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use gpui_kit::RenderImage;
use image::imageops::FilterType;
use image::{DynamicImage, Rgb, RgbImage};
use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::prelude::I420Buffer;

use crate::call_video::{HEIGHT, WIDTH};

/// The app's own pictures: (name in settings, its name shown, two colors).
pub const PRESETS: [(&str, &str, [u8; 3], [u8; 3]); 4] = [
    ("violet", tr_noop!("Violet"), [58, 36, 120], [168, 128, 240]),
    ("dusk", tr_noop!("Dusk"), [36, 28, 72], [236, 132, 96]),
    ("forest", tr_noop!("Forest"), [18, 52, 36], [120, 168, 104]),
    ("ocean", tr_noop!("Ocean"), [10, 36, 84], [72, 170, 196]),
];

/// Your own picture, chosen in App settings.
pub const CUSTOM: &str = "custom";

fn custom_path() -> Option<PathBuf> {
    Some(flaq_core::vault::config_dir()?.join("camera-background.jpg"))
}

/// One of the app's pictures: a diagonal gradient with three soft lights.
fn made(from: [u8; 3], to: [u8; 3], width: u32, height: u32) -> RgbImage {
    let lights = [(0.22, 0.3, 0.28), (0.78, 0.22, 0.2), (0.62, 0.8, 0.32)];
    RgbImage::from_fn(width, height, |x, y| {
        let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
        let t = (u * 0.6 + v * 0.4).clamp(0., 1.);
        let glow: f32 = lights
            .iter()
            .map(|(cx, cy, r)| {
                let d = ((u - cx) * 16. / 9.).hypot(v - cy) / r;
                (1. - d * d).max(0.) * 0.22
            })
            .sum();
        Rgb(std::array::from_fn(|c| {
            let base = from[c] as f32 + (to[c] as f32 - from[c] as f32) * t;
            (base + (255. - base) * glow).min(255.) as u8
        }))
    })
}

/// The picture a background's name stands for, at the camera's size.
pub fn picture(name: &str) -> Option<RgbImage> {
    if name == CUSTOM {
        return image::open(custom_path()?).ok().map(|i| i.to_rgb8());
    }
    let (_, _, from, to) = PRESETS.iter().find(|p| p.0 == name)?;
    Some(made(*from, *to, WIDTH, HEIGHT))
}

/// Keeps a picture from this computer as yours, cropped to the camera's shape.
pub fn save_custom(from: &std::path::Path) -> Result<(), String> {
    let picture = image::open(from).map_err(|_| tr!("That picture could not be read."))?;
    let sized = picture.resize_to_fill(WIDTH, HEIGHT, FilterType::Triangle).to_rgb8();
    let to = custom_path().ok_or_else(|| tr!("There is nowhere to keep the picture."))?;
    sized.save_with_format(&to, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
    *custom_thumbnail().lock().unwrap() = None;
    Ok(())
}

/// A picture as I420 at `w` by `h`, cropped to fill it.
pub fn to_i420(picture: &RgbImage, w: u32, h: u32) -> I420Buffer {
    let rgba = DynamicImage::ImageRgb8(picture.clone()).resize_to_fill(w, h, FilterType::Triangle).to_rgba8();
    let mut out = I420Buffer::new(w, h);
    let (sy, su, sv) = out.strides();
    let (y, u, v) = out.data_mut();
    // libyuv's "ABGR" is R, G, B, A in memory.
    yuv_helper::abgr_to_i420(&rgba, w * 4, y, sy, u, su, v, sv, w as i32, h as i32);
    out
}

/// A small copy for App settings' tiles, as GPUI draws it.
fn render(picture: &RgbImage) -> Arc<RenderImage> {
    let mut small = DynamicImage::ImageRgb8(picture.clone()).resize_to_fill(160, 90, FilterType::Triangle).to_rgba8();
    // GPUI draws B, G, R, A.
    small.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Arc::new(RenderImage::new(vec![image::Frame::new(small)]))
}

/// The app's pictures as tiles, made once.
pub fn preset_thumbnails() -> &'static [Arc<RenderImage>] {
    static MADE: OnceLock<Vec<Arc<RenderImage>>> = OnceLock::new();
    MADE.get_or_init(|| PRESETS.iter().map(|(_, _, from, to)| render(&made(*from, *to, 160, 90))).collect())
}

fn custom_thumbnail() -> &'static Mutex<Option<Arc<RenderImage>>> {
    static MADE: Mutex<Option<Arc<RenderImage>>> = Mutex::new(None);
    &MADE
}

/// Your picture as a tile, if you've chosen one.
pub fn custom_tile() -> Option<Arc<RenderImage>> {
    let mut kept = custom_thumbnail().lock().unwrap();
    if kept.is_none() {
        *kept = picture(CUSTOM).map(|p| render(&p));
    }
    kept.clone()
}
