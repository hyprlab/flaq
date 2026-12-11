//! The servers you're signed in to, as the rail at the window's left edge
//! shows them, like Discord's: each one's icon, or its initials on a color
//! of its own, the one on screen marked, unread and mention counts on the
//! others, and a plus that signs in to one more. Flaq's mark heads it, and
//! a gear at its foot opens the app's settings, under the update button
//! when there's a newer Flaq (update_ui.rs).

use std::sync::Arc;

use flaq_core::models::ServerInfo;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Hsla, Image, ObjectFit, Pixels, SharedString, Stateful, div, img, white};

use crate::app::FlaqApp;
use crate::chrome::{drag_region, owns_press};
use crate::motion::ease_to;
use crate::palette::{Palette, palette};
use crate::rail_folders::{DraggedServer, ServerPreview};
use crate::rail_pop::reach;
use crate::ui::{hue, icon, initials, mark};
use crate::zoom::px;

/// How far a folder's places sit in from the rail's edges.
const FOLDER_INSET: f32 = 12.;
/// A place's face, and the part of Flaq's mark that is drawn: 34 of its 40.
pub const FACE: f32 = 44.;
const MARK_DRAWN: f32 = 34.;

/// The address without its scheme: flaq.example.com.
pub fn host(server: &str) -> &str {
    let rest = server.split("://").nth(1).unwrap_or(server);
    rest.split('/').next().unwrap_or(rest)
}

/// Where a server is, as the sign-in card and settings say it: its host, or
/// the Connect it was added through.
pub fn whereabouts(server: &str) -> String {
    if server.contains("/s/") { tr!("via {connect}", connect = host(server)) } else { host(server).to_owned() }
}

/// What to call a server: its own name, or, while it has the default one,
/// the telling part of its address (flaq.hyprlab.co: Hyprlab).
pub fn label(info: &ServerInfo, server: &str) -> String {
    let name = info.name.trim();
    if !name.is_empty() && !name.eq_ignore_ascii_case("flaq") {
        return name.to_owned();
    }
    if server.contains("/s/") {
        // A Connect's host says nothing about the server it leads to.
        return if name.is_empty() { "Flaq".into() } else { name.to_owned() };
    }
    let host = host(server).split(':').next().unwrap_or_default();
    if host.parse::<std::net::IpAddr>().is_ok() || !host.contains('.') {
        return host.to_owned();
    }
    let mut parts: Vec<&str> = host.split('.').collect();
    parts.pop(); // the top-level domain
    let common = ["www", "chat", "flaq", "app", "im", "messages"];
    let part = parts.iter().rev().find(|p| !common.contains(p)).or(parts.last()).copied().unwrap_or(host);
    let mut chars = part.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// A color that stays with a server's address.
fn seed(server: &str) -> i64 {
    host(server).bytes().fold(0i64, |h, b| h.wrapping_mul(31).wrapping_add(b as i64))
}

/// A server's face: its icon, or its initials on its color.
pub fn face(label: &str, server: &str, icon: Option<Arc<Image>>, size: f32, radius: f32) -> Div {
    let base = div().size(px(size)).flex_none().rounded(px(radius)).overflow_hidden();
    match icon {
        // An image isn't clipped to its parent's corners: it rounds its own.
        Some(image) => base.child(img(image).size_full().rounded(px(radius)).object_fit(ObjectFit::Cover)),
        None => base
            .bg(hue(seed(server)))
            .flex()
            .items_center()
            .justify_center()
            .text_color(white())
            .text_size(px(size * 0.38))
            .font_weight(FontWeight::BOLD)
            .child(initials(label)),
    }
}

/// What the rail shows of one server.
#[derive(Clone)]
pub struct Entry {
    pub label: String,
    pub server: String,
    pub icon: Option<Arc<Image>>,
    pub unread: bool,
    pub mentions: i64,
}

/// What the rail marks of a place: shown on screen, unread, and under the
/// pointer (or its menu open).
#[derive(Clone, Copy, Default)]
pub struct Marks {
    pub on_screen: bool,
    pub unread: bool,
    pub hovered: bool,
}

/// The bar touching the rail's left edge: tall for the server on screen,
/// half height under the pointer, a dot for one with unread messages. It
/// eases from one to the next.
fn pill(p: &Palette, group: &SharedString, marks: Marks) -> Div {
    let height = match marks {
        Marks { on_screen: true, .. } => 36.,
        Marks { hovered: true, .. } => 20.,
        Marks { unread: true, .. } => 8.,
        _ => 0.,
    };
    let ink = p.ink;
    let bar = ease_to(div(), SharedString::from(format!("{group}-pill")), height, move |el, h| {
        el.w(px(4.)).h(px(h.max(0.))).rounded_r(px(4.)).bg(ink)
    });
    div().absolute().left_0().top_0().bottom_0().flex().items_center().child(bar)
}

/// A face's corners: round, easing to a rounded square while its place is
/// open, under the pointer or its menu is.
fn squircle(id: &SharedString, lit: bool, face: impl FnOnce(f32) -> Div + 'static) -> Div {
    let radius = if lit { 14. } else { 22. };
    div().child(ease_to(div(), SharedString::from(format!("{id}-face")), radius, move |el, r| el.child(face(r))))
}

fn badge(p: &Palette, n: i64) -> Div {
    div()
        .absolute()
        .right(px(-4.))
        .bottom(px(-4.))
        .min_w(px(20.))
        .h(px(20.))
        .px(px(5.))
        .rounded_full()
        .border_3()
        .border_color(p.bg)
        .bg(p.danger)
        .text_color(white())
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .flex()
        .items_center()
        .justify_center()
        .child(if n > 99 { "99+".to_owned() } else { n.to_string() })
}

/// One place on the rail: the pill, and `inner`. Its name shows beside it
/// through `rail_pop`.
fn slot(p: &Palette, id: SharedString, marks: Marks, inner: Div) -> Stateful<Div> {
    owns_press(div().id(id.clone()))
        .group(id.clone())
        .relative()
        .w_full()
        .h(px(48.))
        .flex()
        .flex_none()
        .justify_center()
        .items_center()
        .cursor_pointer()
        .child(pill(p, &id, marks))
        .child(inner)
}

/// A round button on the rail, squarer under the pointer or while its
/// place is open: `glyph`, an icon and its color, on `bg`.
pub fn button_slot(p: &Palette, id: &'static str, marks: Marks, bg: Hsla, glyph: (&str, Hsla)) -> Stateful<Div> {
    let face = div().size(px(FACE)).bg(bg).flex().items_center().justify_center().child(icon(glyph.0, 22., glyph.1));
    let face = squircle(&id.into(), marks.on_screen || marks.hovered, move |r| face.rounded(px(r)));
    slot(p, id.into(), marks, face)
}

impl FlaqApp {
    /// A server's place, `inset` in from the rail's edge (in a folder).
    fn entry_slot(&self, p: &Palette, ix: usize, e: Entry, inset: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let on_screen = self.place_shown() && !self.home_open && ix == self.active;
        let id: SharedString = format!("server-{ix}").into();
        let host = host(&e.server).to_owned();
        let tip = if e.label == host || crate::prefs::streamer() {
            e.label.clone()
        } else {
            format!("{} · {host}", e.label)
        };
        let marks = Marks { on_screen, unread: e.unread, hovered: self.rail_lit(&id) || self.rail_menu == Some(ix) };
        let (label, server, picture) = (e.label.clone(), e.server.clone(), e.icon.clone());
        let shown = squircle(&id, on_screen || marks.hovered, move |r| face(&label, &server, picture, FACE, r));
        let inner = div().relative().child(shown).when(e.mentions > 0, |d| d.child(badge(p, e.mentions)));
        let dragged = DraggedServer { server: e.server.clone(), entry_label: e.label.clone() };
        let target = e.server.clone();
        let wash = p.wash;
        let place = slot(p, id.clone(), marks, inner)
            .on_click(cx.listener(move |this, _, window, cx| this.open_server(ix, window, cx)))
            .on_drag(dragged, |d, _, _, cx| cx.new(|_| ServerPreview(d.entry_label.clone())))
            .drag_over::<DraggedServer>(move |s, _, _, _| s.bg(wash))
            .on_drop(cx.listener(move |this, d: &DraggedServer, _, cx| this.drop_onto(d, target.clone(), cx)))
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, _, window, cx| this.open_server_menu(ix, window, cx)),
            );
        self.rail_pop(place, id, tip, reach(inset, FACE), self.server_menu(ix, cx), cx)
    }

    /// A folder: closed, its servers' faces in small; open, its servers.
    fn folder_slot(&self, p: &Palette, f: usize, entries: &[Entry], cx: &mut Context<Self>) -> Div {
        let folder = &self.vault.folders[f];
        let members: Vec<(usize, &Entry)> =
            entries.iter().enumerate().filter(|(_, e)| folder.servers.contains(&e.server)).collect();
        let unread = members.iter().any(|(_, e)| e.unread);
        let mentions: i64 = members.iter().map(|(_, e)| e.mentions).sum();
        let tip = if folder.name.is_empty() {
            members.iter().map(|(_, e)| e.label.clone()).collect::<Vec<_>>().join(", ")
        } else {
            folder.name.clone()
        };
        let id: SharedString = format!("folder-{f}").into();
        let first = members.first().map(|(_, e)| e.server.clone()).unwrap_or_default();
        let (head, wash) =
            (if folder.open { self.folder_head(p, folder) } else { self.folder_face(p, folder, entries) }, p.wash);
        let marks = Marks { on_screen: false, unread: unread && !folder.open, hovered: self.rail_lit(&id) };
        let head = slot(
            p,
            id.clone(),
            marks,
            div().relative().child(head).when(!folder.open && mentions > 0, |d| d.child(badge(p, mentions))),
        )
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_folder(f, cx)))
        .on_mouse_down(
            gpui_kit::MouseButton::Right,
            cx.listener(move |this, _, window, cx| this.open_folder_menu(f, window, cx)),
        )
        .drag_over::<DraggedServer>(move |s, _, _, _| s.bg(wash))
        .on_drop(cx.listener(move |this, d: &DraggedServer, _, cx| this.drop_onto(d, first.clone(), cx)));
        let head = self.rail_pop(head, id, tip, reach(FOLDER_INSET, FACE), self.folder_menu(f, cx), cx);
        let mut inner = div().flex().flex_col().mx(px(FOLDER_INSET)).rounded(px(16.)).child(head);
        if folder.open {
            inner = inner.bg(self.folder_color(p, folder).opacity(0.12));
            for (ix, e) in members {
                inner = inner.child(self.gap(p, Some(e.server.clone()), cx)).child(self.entry_slot(
                    p,
                    ix,
                    e.clone(),
                    FOLDER_INSET,
                    cx,
                ));
            }
        }
        inner
    }

    /// Whether the window shows a server or Home, and not the add-a-server
    /// page or app settings, which mark their own place on the rail.
    fn place_shown(&self) -> bool {
        self.adding.is_none() && self.app_settings.is_none()
    }

    /// Flaq's mark: Home, with your direct messages and friends from everywhere.
    fn home_slot(&self, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        // With no server, the welcome or the home account is what shows.
        let on = (self.home_open || self.accounts.is_empty()) && self.place_shown();
        let marks = Marks { on_screen: on, hovered: self.rail_lit("home"), ..Marks::default() };
        let place = slot(p, "home".into(), marks, div().child(mark(40.)))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_home(cx)));
        self.rail_pop(place, "home".into(), tr!("Home"), reach(0., MARK_DRAWN), None, cx)
    }

    fn add_slot(&self, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.adding.is_some();
        let glyph = ("plus", if on { p.accent_ink } else { p.accent });
        let marks = Marks { on_screen: on, hovered: self.rail_lit("server-add"), ..Marks::default() };
        let place = button_slot(p, "server-add", marks, if on { p.accent_fill } else { p.hover }, glyph)
            .on_click(cx.listener(|this, _, window, cx| this.start_adding(window, cx)));
        self.rail_pop(place, "server-add".into(), tr!("Add a server"), reach(0., FACE), None, cx)
    }

    /// The app's settings, at the rail's foot: what isn't any one server's.
    fn settings_slot(&self, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.app_settings.is_some();
        let glyph = ("settings", if on { p.ink } else { p.muted });
        let marks = Marks { on_screen: on, hovered: self.rail_lit("app-settings"), ..Marks::default() };
        let place =
            button_slot(p, "app-settings", marks, if on { p.selected } else { p.hover }, glyph).on_click(cx.listener(
                |this, _, window, cx| this.open_app_settings(crate::app_settings::AppSection::Appearance, window, cx),
            ));
        self.rail_pop(place, "app-settings".into(), tr!("App settings"), reach(0., FACE), None, cx)
    }

    /// The rail, at the window's left edge; between its icons it moves the window.
    pub fn rail(&self, corner: Pixels, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let entries: Vec<Entry> = self.accounts.iter().map(|a| a.entry(cx)).collect();
        let mut slots: Vec<gpui_kit::AnyElement> = Vec::new();
        let mut drawn = std::collections::HashSet::new();
        for (ix, e) in entries.iter().enumerate() {
            match self.folder_of(&e.server) {
                Some(f) if drawn.insert(f) => {
                    slots.push(self.gap(&p, Some(e.server.clone()), cx).into_any_element());
                    slots.push(self.folder_slot(&p, f, &entries, cx).into_any_element());
                }
                Some(_) => {}
                None => {
                    slots.push(self.gap(&p, Some(e.server.clone()), cx).into_any_element());
                    slots.push(self.entry_slot(&p, ix, e.clone(), 0., cx).into_any_element());
                }
            }
        }
        slots.push(self.gap(&p, None, cx).into_any_element());
        drag_region(div())
            .w(px(72.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(p.bg)
            .rounded_tl(corner)
            .rounded_bl(corner)
            .border_r_1()
            .border_color(p.line)
            .child(
                div()
                    .id("rail")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .py(px(14.))
                    .child(self.home_slot(&p, cx))
                    .child(div().flex_none().mx_auto().w(px(32.)).h(px(2.)).rounded_full().bg(p.line))
                    .children(slots)
                    .child(self.add_slot(&p, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .pb(px(12.))
                    .children(self.update_slot(&p, cx))
                    .child(self.settings_slot(&p, cx)),
            )
    }
}
