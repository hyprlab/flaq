//! How people show, as Discord has it: online, idle, do not disturb, or
//! offline (which is also how someone invisible shows). The mark in an
//! avatar's corner draws each with its own shape as well as its color, so
//! it reads without color: a dot, a moon, a bar, a ring.

use flaq_core::models::Presence;
use gpui_kit::prelude::*;
use gpui_kit::{Div, Hsla, div};

use crate::palette::Palette;
use crate::workspace::Workspace;
use crate::zoom::px;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Online,
    Idle,
    Dnd,
    Offline,
}

impl Shown {
    pub fn parse(text: &str) -> Shown {
        match text {
            "online" | "active" => Shown::Online,
            "idle" => Shown::Idle,
            "dnd" => Shown::Dnd,
            _ => Shown::Offline,
        }
    }

    pub fn label(self) -> String {
        match self {
            Shown::Online => tr!("Online"),
            Shown::Idle => tr!("Idle"),
            Shown::Dnd => tr!("Do Not Disturb"),
            Shown::Offline => tr!("Offline"),
        }
    }

    pub fn is_on(self) -> bool {
        self != Shown::Offline
    }
}

/// Who shows as what, from the server's presence map; a server older than
/// statuses lists only the active.
pub fn from_map(map: &Presence) -> std::collections::HashMap<i64, Shown> {
    let mut shown: std::collections::HashMap<i64, Shown> = map.active.iter().map(|id| (*id, Shown::Online)).collect();
    for (id, status) in &map.status {
        if let Ok(id) = id.parse() {
            shown.insert(id, Shown::parse(status));
        }
    }
    shown
}

/// The mark itself, `size` across with a `ring` around it the color of
/// what it sits on.
pub fn mark(p: &Palette, shown: Shown, ring: Hsla, size: f32) -> Div {
    let inner = size - 4.;
    let base = div()
        .relative()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .border_2()
        .border_color(ring)
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center();
    match shown {
        Shown::Online => base.bg(p.online),
        Shown::Idle => base.bg(p.idle).child(
            div()
                .absolute()
                .top(px(-inner * 0.14))
                .left(px(-inner * 0.14))
                .size(px(inner * 0.64))
                .rounded_full()
                .bg(ring),
        ),
        Shown::Dnd => {
            base.bg(p.dnd).child(div().w(px(inner * 0.62)).h(px((inner * 0.24).max(2.))).rounded(px(1.)).bg(ring))
        }
        Shown::Offline => base.bg(p.offline).child(div().size(px(inner * 0.44)).rounded_full().bg(ring)),
    }
}

/// The mark in an avatar's lower right corner.
pub fn corner(p: &Palette, shown: Shown, ring: Hsla, size: f32) -> Div {
    div().absolute().right(px(-2.)).bottom(px(-2.)).child(mark(p, shown, ring, size))
}

impl Workspace {
    /// How someone shows now; you, as you chose, while connected.
    pub fn shown(&self, user_id: i64) -> Shown {
        if user_id == self.me.id {
            return match (self.connected, self.me.presence.as_deref()) {
                (false, _) | (_, Some("invisible")) => Shown::Offline,
                (_, Some(chosen)) => Shown::parse(chosen),
                (_, None) if self.me.away => Shown::Idle,
                _ => Shown::Online,
            };
        }
        self.presence.get(&user_id).copied().unwrap_or(Shown::Offline)
    }
}
