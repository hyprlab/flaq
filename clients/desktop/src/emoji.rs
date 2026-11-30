//! Emoji, drawn from the app's own font, "Flaq Emoji" (assets/fonts,
//! made by dev/emoji-font.py): every emoji in text is given that family by
//! name, so a system emoji font the text system can't paint, such as
//! Fedora's COLRv1 one, is never what draws it.

use gpui_kit::prelude::*;
use gpui_kit::{Div, TextRun, div, px};

pub const FAMILY: &str = "Flaq Emoji";

/// `runs` over `text` again, split so every emoji is in the emoji family.
pub fn with_emoji_font(text: &str, runs: Vec<TextRun>) -> Vec<TextRun> {
    let found = flaq_core::emoji::ranges(text);
    if found.is_empty() {
        return runs;
    }
    let mut out = Vec::with_capacity(runs.len() + found.len() * 2);
    let mut start = 0;
    for run in runs {
        let end = start + run.len;
        let mut at = start;
        for r in found.iter().filter(|r| r.start < end && r.end > start) {
            let (s, e) = (r.start.max(start), r.end.min(end));
            if s > at {
                out.push(TextRun { len: s - at, ..run.clone() });
            }
            let mut emoji = TextRun { len: e - s, ..run.clone() };
            emoji.font.family = FAMILY.into();
            out.push(emoji);
            at = e;
        }
        if end > at {
            out.push(TextRun { len: end - at, ..run });
        }
        start = end;
    }
    out
}

/// One emoji, or a string of them, on its own: a reaction, a status.
pub fn glyph(text: impl Into<gpui_kit::SharedString>, size: f32) -> Div {
    div().font_family(FAMILY).text_size(px(size)).line_height(px(size * 1.25)).child(text.into())
}

/// A custom emoji's picture, `size` square, from its full address
/// (pictures.rs); an empty square of that size until it has arrived.
pub fn custom(url: &str, size: f32, cx: &gpui_kit::App) -> Div {
    let square = div().size(px(size)).flex_none();
    match crate::pictures::picture(url, cx) {
        Some(image) => square.child(gpui_kit::img(image).size(px(size)).object_fit(gpui_kit::ObjectFit::Contain)),
        None => square,
    }
}
