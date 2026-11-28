//! Everything the app draws that isn't code: Inter (static weights made
//! from the web client's variable font), the web client's icons as SVG,
//! and the app icon.

use std::borrow::Cow;

use gpui_kit::{App, AssetSource, Result, SharedString};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "assets"]
#[include = "icons/*.svg"]
#[include = "img/*.png"]
#[include = "fonts/*.ttf"]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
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
    let fonts =
        Assets::iter().filter(|p| p.starts_with("fonts/")).filter_map(|p| Assets::get(&p)).map(|f| f.data).collect();
    cx.text_system().add_fonts(fonts).expect("the bundled fonts load");
}
