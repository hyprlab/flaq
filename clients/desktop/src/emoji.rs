//! Emoji, drawn as pictures (assets/emoji.pack, made by
//! dev/emoji-images.py from Noto Color Emoji) rather than from a font: GPUI
//! paints color-bitmap fonts on Linux but only COLR fonts on Windows, so a
//! picture is the one way they look the same everywhere. Text is cut into
//! words and emoji where it has any (rich.rs); an emoji the pack doesn't
//! have stays text, for the system's font to draw.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::zoom::px;
use gpui_kit::prelude::*;
use gpui_kit::{Div, ObjectFit, SharedString, div, img};

/// The pack, read once.
static PACK: LazyLock<Vec<u8>> =
    LazyLock::new(|| crate::assets::Assets::get("emoji.pack").map(|f| f.data.into_owned()).unwrap_or_default());

/// The pack's index: each picture's name, and where its bytes are.
static INDEX: LazyLock<HashMap<String, (usize, usize)>> = LazyLock::new(|| {
    let data = &*PACK;
    if data.len() < 4 {
        return HashMap::new();
    }
    let len = u32::from_le_bytes(data[..4].try_into().expect("four bytes")) as usize;
    let index: HashMap<String, (usize, usize)> = serde_json::from_slice(&data[4..4 + len]).unwrap_or_default();
    index.into_iter().map(|(name, (at, n))| (name, (4 + len + at, n))).collect()
});

/// The bytes of picture `name` (its code points in hex), from the pack.
pub fn bytes(name: &str) -> Option<Vec<u8>> {
    let (at, n) = *INDEX.get(name)?;
    PACK.get(at..at + n).map(<[u8]>::to_vec)
}

/// An emoji's picture name: its code points in hex, U+FE0F left out.
fn name_of(emoji: &str) -> String {
    emoji.chars().filter(|c| *c != '\u{fe0f}').map(|c| format!("{:x}", c as u32)).collect::<Vec<_>>().join("-")
}

/// A stretch of text: words, or one emoji the pack has a picture for.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    Emoji(String),
}

/// `text` cut into text and emoji: within each run of emoji, the longest
/// sequence the pack has, then the next.
pub fn parts(text: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let mut last = 0;
    let push_text = |out: &mut Vec<Part>, s: &str| {
        if s.is_empty() {
            return;
        }
        match out.last_mut() {
            Some(Part::Text(t)) => t.push_str(s),
            _ => out.push(Part::Text(s.to_owned())),
        }
    };
    for range in flaq_core::emoji::ranges(text) {
        push_text(&mut out, &text[last..range.start]);
        let run = &text[range.clone()];
        let ends: Vec<usize> = run.char_indices().map(|(i, c)| i + c.len_utf8()).collect();
        let mut at = 0;
        while at < run.len() {
            let found = ends.iter().rev().filter(|e| **e > at).find(|e| INDEX.contains_key(&name_of(&run[at..**e])));
            match found {
                Some(end) => {
                    out.push(Part::Emoji(name_of(&run[at..*end])));
                    at = *end;
                }
                None => {
                    let next = ends.iter().find(|e| **e > at).copied().unwrap_or(run.len());
                    push_text(&mut out, &run[at..next]);
                    at = next;
                }
            }
        }
        last = range.end;
    }
    push_text(&mut out, &text[last..]);
    out
}

/// One emoji's picture, `size` square.
pub fn picture(name: &str, size: f32) -> Div {
    let path = SharedString::from(format!("emoji/{name}.webp"));
    div().size(px(size)).flex_none().child(img(path).size(px(size)).object_fit(ObjectFit::Contain))
}

/// An emoji, or a string of them, on its own: a reaction, a status, the
/// picker. What isn't an emoji the pack has is drawn as text.
pub fn glyph(text: impl Into<SharedString>, size: f32) -> Div {
    let text: SharedString = text.into();
    div().flex().items_center().gap(px(size * 0.1)).children(parts(&text).into_iter().map(|part| match part {
        Part::Emoji(name) => picture(&name, size).into_any_element(),
        Part::Text(t) => div().text_size(px(size)).line_height(px(size * 1.25)).child(t).into_any_element(),
    }))
}

/// A custom emoji's picture, `size` square, from its full address
/// (pictures.rs); an empty square of that size until it has arrived.
pub fn custom(url: &str, size: f32, cx: &gpui_kit::App) -> Div {
    let square = div().size(px(size)).flex_none();
    match crate::pictures::picture(url, cx) {
        // An element id keeps an animated emoji's frame, so it moves (unless
        // motion is reduced); each copy of one moves in step.
        Some(image) if !crate::prefs::reduced_motion() => square.child(
            gpui_kit::img(image)
                .id(gpui_kit::ElementId::Name(format!("emoji-{url}").into()))
                .size(px(size))
                .object_fit(ObjectFit::Contain),
        ),
        Some(image) => square.child(gpui_kit::img(image).size(px(size)).object_fit(ObjectFit::Contain)),
        None => square,
    }
}

#[cfg(test)]
mod tests {
    use super::{Part, parts};

    #[test]
    fn text_is_cut_into_words_and_emoji() {
        let cut = parts("ok 👍🏽👍 then 🇫🇷!");
        assert_eq!(
            cut,
            vec![
                Part::Text("ok ".into()),
                Part::Emoji("1f44d-1f3fd".into()),
                Part::Emoji("1f44d".into()),
                Part::Text(" then ".into()),
                Part::Emoji("1f1eb-1f1f7".into()),
                Part::Text("!".into()),
            ]
        );
        assert_eq!(parts("❤️"), vec![Part::Emoji("2764".into())]);
        assert_eq!(parts("plain"), vec![Part::Text("plain".into())]);
    }
}
