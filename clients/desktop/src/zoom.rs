//! Zoom, as Discord's: every size the app draws goes through `px` here, so
//! App settings > Appearance can make the whole window larger or smaller
//! (80% to 150%), and the chat's text has its own size besides. Both are
//! kept as plain numbers read where a size is drawn.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui_kit::Pixels;

static ZOOM: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0
static CHAT: AtomicU32 = AtomicU32::new(0x3F80_0000);

pub const ZOOMS: [f32; 6] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5];
pub const CHAT_SIZES: [f32; 5] = [0.85, 1.0, 1.15, 1.3, 1.5];

pub fn set(zoom: f32, chat: f32) {
    let pick = |v: f32, all: &[f32]| if all.contains(&v) { v } else { 1.0 };
    ZOOM.store(pick(zoom, &ZOOMS).to_bits(), Ordering::Relaxed);
    CHAT.store(pick(chat, &CHAT_SIZES).to_bits(), Ordering::Relaxed);
}

pub fn zoom() -> f32 {
    f32::from_bits(ZOOM.load(Ordering::Relaxed))
}

/// The chat's text size, as a share of the usual.
pub fn chat() -> f32 {
    f32::from_bits(CHAT.load(Ordering::Relaxed))
}

/// A size in the app's own units, at the zoom chosen.
#[inline]
pub fn px(v: f32) -> Pixels {
    gpui_kit::px(v * zoom())
}

/// A size in the chat's text, at the zoom and the chat's own size.
#[inline]
pub fn chat_px(v: f32) -> Pixels {
    gpui_kit::px(v * zoom() * chat())
}
