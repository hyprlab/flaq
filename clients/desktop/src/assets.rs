//! Everything the app draws that isn't code: Inter (static weights made
//! from Inter's variable font), Flaq's icons as SVG, the app icon, and the
//! emoji's pictures, served from their pack as emoji/NAME.webp (emoji.rs).
//! The Linux build adds Noto Color Emoji as a font, renamed "Flaq Emoji"
//! (dev/emoji-font.py), for the emoji typed into text boxes: GPUI paints
//! none of the COLRv1 emoji fonts Linux systems ship. Windows has its own.

use std::borrow::Cow;

use gpui_kit::{App, AssetSource, Result, SharedString};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "assets"]
#[include = "icons/*.svg"]
#[include = "img/*.png"]
#[include = "fonts/*.ttf"]
#[include = "emoji.pack"]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(name) = path.strip_prefix("emoji/").and_then(|p| p.strip_suffix(".webp")) {
            return Ok(crate::emoji::bytes(name).map(Cow::Owned));
        }
        if let Some(file) = Self::get(path) {
            return Ok(Some(file.data));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(Self::iter().filter(|p| p.starts_with(path)).map(|p| p.to_string().into()).collect())
    }
}

pub fn load_fonts(cx: &App) {
    let fonts = Assets::iter().filter(|p| p.starts_with("fonts/")).filter_map(|p| Assets::get(&p)).map(|f| f.data);
    #[cfg(target_os = "linux")]
    let fonts = fonts.chain([Cow::Borrowed(&include_bytes!("../assets/linux/FlaqEmoji.ttf")[..])]);
    cx.text_system().add_fonts(fonts.collect()).expect("the bundled fonts load");
}

/// Has the window's text fall back to the emoji font for an emoji Inter
/// lacks (only Linux carries one; Windows falls back to Segoe UI Emoji).
#[cfg(target_os = "linux")]
pub fn emoji_fallback<E: gpui_kit::Styled>(mut el: E) -> E {
    el.text_style().font_fallbacks = Some(gpui_kit::FontFallbacks::from_fonts(vec!["Flaq Emoji".into()]));
    el
}

#[cfg(not(target_os = "linux"))]
pub fn emoji_fallback<E: gpui_kit::Styled>(el: E) -> E {
    el
}
