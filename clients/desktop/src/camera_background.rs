//! Camera backgrounds, as Discord has them: what's behind you blurred, or
//! one of the app's own pictures or one of yours in its place. Which
//! pixels are you comes from MediaPipe's selfie segmentation model, run
//! with tract on each frame before it is shown or sent, so the others only
//! ever receive the frame with the background already changed.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use gpui_kit::App;
use livekit::webrtc::native::yuv_helper;
use livekit::webrtc::prelude::{I420Buffer, VideoBuffer};
use tract_onnx::prelude::*;

use crate::camera_pictures;

const MODEL: &[u8] = include_bytes!("../models/selfie-segmentation.onnx");
/// The model sees the frame at this size, square.
const SIDE: usize = 256;

type Plan = Arc<TypedRunnableModel>;

/// The background chosen now, and a count that says when it changed.
static CHOSEN: Mutex<String> = Mutex::new(String::new());
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// Follows App settings' choice from the start.
pub fn init(cx: &mut App) {
    follow(cx);
    cx.observe_global::<crate::prefs::Now>(follow).detach();
}

fn follow(cx: &mut App) {
    // Before the preferences are read there's nothing to follow yet.
    let Some(now) = cx.try_global::<crate::prefs::Now>() else { return };
    let wanted = now.0.voice.video_background.clone();
    let mut now = CHOSEN.lock().unwrap();
    if *now != wanted {
        *now = wanted;
        CHANGES.fetch_add(1, Ordering::Relaxed);
    }
}

/// Says the chosen picture changed though its name didn't: a new one of yours.
pub fn changed() {
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

/// The model, made ready once; None if it can't be.
fn plan() -> Option<Plan> {
    static PLAN: OnceLock<Option<Plan>> = OnceLock::new();
    PLAN.get_or_init(|| {
        let made = tract_onnx::onnx()
            .model_for_read(&mut &MODEL[..])
            .and_then(|m| m.with_input_fact(0, f32::fact([1, SIDE, SIDE, 3]).into()))
            .and_then(|m| m.into_optimized())
            .and_then(|m| m.into_runnable());
        made.map_err(|err| eprintln!("flaq: camera backgrounds: {err}")).ok()
    })
    .clone()
}

/// What goes behind you.
enum Behind {
    Nothing,
    Blur,
    /// A picture, as I420 at the frame's size once a frame has come.
    Picture(image::RgbImage, Option<I420Buffer>),
}

/// A camera's background, applied frame by frame on its thread.
pub struct Effect {
    seen: u64,
    behind: Behind,
    /// The last mask, which each new one is blended with so edges don't flicker.
    mask: Vec<f32>,
    /// Frames so far: the model runs on every other one, which halves its
    /// cost and still follows you closely.
    frames: u64,
}

impl Default for Effect {
    fn default() -> Self {
        Self { seen: u64::MAX, behind: Behind::Nothing, mask: vec![0.; SIDE * SIDE], frames: 0 }
    }
}

impl Effect {
    /// The frame with its background changed, or as it came.
    pub fn apply(&mut self, mut frame: I420Buffer) -> I420Buffer {
        self.follow();
        if matches!(self.behind, Behind::Nothing) {
            return frame;
        }
        let Some(plan) = plan() else { return frame };
        self.frames += 1;
        if !self.frames.is_multiple_of(2) && segment(&plan, &mut frame, &mut self.mask).is_none() {
            return frame;
        }
        let (w, h) = (frame.width(), frame.height());
        let blur;
        let behind = match &mut self.behind {
            Behind::Blur => {
                blur = blurred(&mut frame);
                &blur
            }
            Behind::Picture(picture, sized) => {
                if sized.as_ref().is_none_or(|s| (s.width(), s.height()) != (w, h)) {
                    *sized = Some(camera_pictures::to_i420(picture, w, h));
                }
                match sized {
                    Some(s) => &*s,
                    None => return frame,
                }
            }
            Behind::Nothing => return frame,
        };
        composite(frame, behind, &self.mask)
    }

    fn follow(&mut self) {
        let now = CHANGES.load(Ordering::Relaxed);
        if now == self.seen {
            return;
        }
        self.seen = now;
        let chosen = CHOSEN.lock().unwrap().clone();
        self.behind = match chosen.as_str() {
            "" => Behind::Nothing,
            "blur" => Behind::Blur,
            name => camera_pictures::picture(name).map_or(Behind::Nothing, |p| Behind::Picture(p, None)),
        };
    }
}

/// Where you are in the frame, blended into `mask`: SIDE by SIDE, 1 for
/// you, 0 for what's behind.
fn segment(plan: &Plan, frame: &mut I420Buffer, mask: &mut [f32]) -> Option<()> {
    let small = frame.scale(SIDE as i32, SIDE as i32);
    let (sy, su, sv) = small.strides();
    let (y, u, v) = small.data();
    let mut rgba = vec![0u8; SIDE * SIDE * 4];
    // libyuv's "ABGR" is R, G, B, A in memory.
    yuv_helper::i420_to_abgr(y, sy, u, su, v, sv, &mut rgba, SIDE as u32 * 4, SIDE as i32, SIDE as i32);
    let input: Vec<f32> =
        rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).map(|c| c as f32 / 255.).collect();
    let tensor = Tensor::from_shape(&[1, SIDE, SIDE, 3], &input).ok()?;
    let out = plan.run(tvec!(tensor.into())).ok()?;
    let fresh = out[0].to_plain_array_view::<f32>().ok()?;
    for (old, new) in mask.iter_mut().zip(fresh.iter()) {
        *old = *old * 0.35 + new * 0.65;
    }
    Some(())
}

/// What's behind you, out of focus: the frame made tiny, then large again.
fn blurred(frame: &mut I420Buffer) -> I420Buffer {
    let (w, h) = (frame.width() as i32, frame.height() as i32);
    frame.scale((w / 40).max(2) & !1, (h / 40).max(2) & !1).scale((w / 10) & !1, (h / 10) & !1).scale(w, h)
}

/// You over what's behind you, by the mask, sharpened a little at its edge.
fn composite(mut front: I420Buffer, behind: &I420Buffer, mask: &[f32]) -> I420Buffer {
    let (w, h) = (front.width() as usize, front.height() as usize);
    // The mask at the frame's size: libyuv scales it as a picture's brightness.
    let mut small = I420Buffer::new(SIDE as u32, SIDE as u32);
    let (stride, _, _) = small.strides();
    let (y, _, _) = small.data_mut();
    for (row, line) in mask.chunks(SIDE).enumerate() {
        for (x, m) in line.iter().enumerate() {
            let a = ((m - 0.25) / 0.5).clamp(0., 1.);
            y[row * stride as usize + x] = (a * 255.) as u8;
        }
    }
    let alpha = small.scale(w as i32, h as i32);
    let (alpha_stride, _, _) = alpha.strides();
    let (alpha, _, _) = alpha.data();
    let (fs, fus, fvs) = front.strides();
    let (bs, bus, bvs) = behind.strides();
    let (by, bu, bv) = behind.data();
    let (fy, fu, fv) = front.data_mut();
    let mix = |f: &mut u8, b: u8, a: u8| {
        *f = ((*f as u32 * a as u32 + b as u32 * (255 - a as u32)) / 255) as u8;
    };
    for row in 0..h {
        for x in 0..w {
            let a = alpha[row * alpha_stride as usize + x];
            mix(&mut fy[row * fs as usize + x], by[row * bs as usize + x], a);
            if row % 2 == 0 && x % 2 == 0 {
                let (r, c) = (row / 2, x / 2);
                mix(&mut fu[r * fus as usize + c], bu[r * bus as usize + c], a);
                mix(&mut fv[r * fvs as usize + c], bv[r * bvs as usize + c], a);
            }
        }
    }
    front
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_runs() {
        let plan = plan().expect("the model loads");
        let mut frame = I420Buffer::new(1280, 720);
        let mut mask = vec![0.; SIDE * SIDE];
        for _ in 0..3 {
            let start = std::time::Instant::now();
            segment(&plan, &mut frame, &mut mask).expect("a mask");
            eprintln!("one frame: {:?}", start.elapsed());
        }
        assert_eq!(mask.len(), SIDE * SIDE);
        assert!(mask.iter().all(|m| (0. ..=1.).contains(m)));
    }
}
