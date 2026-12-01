//! Flaq's design tokens (docs/DESIGN.md#tokens), light and dark, as a
//! global the views read, and pushed into the component library's theme so
//! its inputs match.

use gpui_kit::component::theme::Theme;
use gpui_kit::{App, Global, Hsla, Rgba, Window, WindowAppearance, rgb, rgba};

#[derive(Clone, Copy)]
pub struct Palette {
    pub accent: Hsla,
    pub accent_fill: Hsla,
    pub accent_ink: Hsla,
    pub mention_ink: Hsla,
    pub online: Hsla,
    pub idle: Hsla,
    pub dnd: Hsla,
    pub offline: Hsla,
    pub danger: Hsla,
    pub bg: Hsla,
    pub panel: Hsla,
    pub surface: Hsla,
    pub field: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub line: Hsla,
    pub line_strong: Hsla,
    pub wash: Hsla,
    pub highlight: Hsla,
    pub selected: Hsla,
    pub hover: Hsla,
    pub chat: Hsla,
    pub msg_hover: Hsla,
    pub code_ink: Hsla,
}

impl Global for Palette {}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn ca(hex: u32) -> Hsla {
    let color: Rgba = rgba(hex);
    color.into()
}

pub const LIGHT: fn() -> Palette = || Palette {
    accent: c(0x5F35F3),
    accent_fill: c(0x5F35F3),
    accent_ink: c(0xFFFFFF),
    mention_ink: c(0x4B33D6),
    online: c(0x1FA463),
    idle: c(0xD9900B),
    dnd: c(0xD83A3F),
    offline: c(0x8A8A8A),
    danger: c(0xAC362E),
    bg: c(0xF6F6F6),
    panel: c(0xEFEFEF),
    surface: c(0xFFFFFF),
    field: c(0xF3F3F3),
    ink: c(0x191919),
    muted: c(0x555555),
    faint: c(0x616161),
    line: c(0xE4E4E4),
    line_strong: c(0xD4D4D4),
    wash: ca(0x5F35F31A),
    highlight: ca(0xFFC40029),
    selected: c(0xE2E2E2),
    hover: c(0xE8E8E8),
    chat: c(0xFFFFFF),
    msg_hover: c(0xF7F7F8),
    code_ink: c(0xC7254E),
};

pub const DARK: fn() -> Palette = || Palette {
    accent: c(0x9D84F5),
    mention_ink: c(0x9D84F5),
    online: c(0x3DD68C),
    idle: c(0xF0B232),
    dnd: c(0xF0565A),
    offline: c(0x8A8A8A),
    danger: c(0xEC7A70),
    bg: c(0x202020),
    panel: c(0x1A1A1A),
    surface: c(0x292929),
    field: c(0x222222),
    ink: c(0xECECEC),
    muted: c(0xB0B0B0),
    faint: c(0x9A9A9A),
    line: c(0x373737),
    line_strong: c(0x474747),
    wash: ca(0x9D84F51F),
    highlight: ca(0xFFC4001A),
    selected: ca(0x9D84F51F),
    hover: ca(0x9D84F51F),
    chat: c(0x222222),
    msg_hover: c(0x282828),
    code_ink: c(0xFF9BB0),
    ..LIGHT()
};

/// The person's choice: "light", "dark", or "system" to follow the computer.
pub struct ThemePref(pub String);

impl Global for ThemePref {}

pub fn palette(cx: &App) -> Palette {
    *cx.global::<Palette>()
}

pub fn set_preference(pref: &str, window: &mut Window, cx: &mut App) {
    cx.set_global(ThemePref(pref.to_owned()));
    apply(window, cx);
}

/// The person's theme, or the system's light or dark appearance.
pub fn apply(window: &mut Window, cx: &mut App) {
    let system = matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
    let dark = match cx.try_global::<ThemePref>().map(|p| p.0.as_str()) {
        Some("dark") => true,
        Some("light") => false,
        _ => system,
    };
    let p = if dark { DARK() } else { LIGHT() };
    cx.set_global(p);
    let mode = if dark { WindowAppearance::Dark } else { WindowAppearance::Light };
    Theme::change(mode, None, cx);
    Theme::update(cx, |t| {
        t.font_family = "Inter".into();
        t.font_size = gpui_kit::px(15.);
        t.radius = gpui_kit::px(10.);
        // The app draws the window's surface and outline itself (chrome.rs),
        // so the corners can stay round whenever the window is not maximized.
        t.window_radius = gpui_kit::px(crate::chrome::RADIUS);
        t.colors.window_border = gpui_kit::transparent_black();
        t.colors.background = gpui_kit::transparent_black();
        t.colors.foreground = p.ink;
        t.colors.border = p.line_strong;
        t.colors.input = p.line;
        t.colors.ring = p.accent;
        t.colors.caret = p.accent;
        t.colors.selection = p.wash;
        t.colors.primary = p.accent_fill;
        t.colors.primary_foreground = p.accent_ink;
        t.colors.muted_foreground = p.faint;
        t.colors.accent = p.hover;
        t.colors.accent_foreground = p.ink;
        t.colors.popover = p.surface;
        t.colors.popover_foreground = p.ink;
        t.colors.scrollbar_thumb = p.line_strong;
    });
}
