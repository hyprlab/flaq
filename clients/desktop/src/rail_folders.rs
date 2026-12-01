//! Arranging the rail, as Discord's: drag a server between two others to
//! move it, or onto another to put both in a folder (or into the folder it
//! is in). A folder shows its servers' faces in small until opened; its
//! right-click menu names and colors it, or takes the folder apart. The
//! order and the folders are kept on this computer (the vault).

use flaq_core::vault::Folder;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Render, Stateful, Window, div};

use crate::app::FlaqApp;
use crate::palette::{Palette, palette};
use crate::servers::{Entry, face};
use crate::ui::icon;
use crate::zoom::px;

/// A server picked up from the rail.
#[derive(Clone)]
pub struct DraggedServer {
    pub server: String,
    pub entry_label: String,
}

pub struct ServerPreview(pub String);

impl Render for ServerPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        div()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(10.))
            .bg(p.surface)
            .border_1()
            .border_color(p.line)
            .child(self.0.clone())
    }
}

/// Folder colors offered; 0 is the accent.
pub const FOLDER_COLORS: [i64; 6] = [0, 0x2F7DD1, 0x10B981, 0xE6A700, 0xD83A3F, 0x495057];

impl FlaqApp {
    pub fn folder_of(&self, server: &str) -> Option<usize> {
        self.vault.folders.iter().position(|f| f.servers.iter().any(|s| s == server))
    }

    fn index_of(&self, server: &str) -> Option<usize> {
        self.accounts.iter().position(|a| a.server == server)
    }

    /// Moves `server` to sit before `before` (None: at the end), in the rail
    /// and in the vault, keeping the one on screen.
    fn place(&mut self, server: &str, before: Option<&str>) {
        let on_screen = self.accounts.get(self.active).map(|a| a.server.clone());
        let Some(from) = self.index_of(server) else { return };
        let account = self.accounts.remove(from);
        let at = before.and_then(|b| self.index_of(b)).unwrap_or(self.accounts.len());
        self.accounts.insert(at, account);
        let order: Vec<String> = self.accounts.iter().map(|a| a.server.clone()).collect();
        self.vault.sessions.sort_by_key(|s| order.iter().position(|o| *o == s.server).unwrap_or(usize::MAX));
        self.active = on_screen.and_then(|s| self.index_of(&s)).unwrap_or(0);
    }

    fn leave_folder(&mut self, server: &str) {
        for f in &mut self.vault.folders {
            f.servers.retain(|s| s != server);
        }
        self.vault.folders.retain(|f| f.servers.len() > 1);
    }

    /// Dropped between servers: moved there, out of any folder but the one
    /// it lands in.
    pub fn drop_before(&mut self, dragged: &DraggedServer, before: Option<String>, cx: &mut Context<Self>) {
        if before.as_deref() == Some(dragged.server.as_str()) {
            return;
        }
        let landing = before.as_deref().and_then(|b| self.folder_of(b));
        if landing.is_none() || landing != self.folder_of(&dragged.server) {
            self.leave_folder(&dragged.server);
        }
        self.place(&dragged.server, before.as_deref());
        self.save();
        cx.notify();
    }

    /// Dropped onto a server: into its folder, or a new one with both.
    pub fn drop_onto(&mut self, dragged: &DraggedServer, target: String, cx: &mut Context<Self>) {
        if target == dragged.server {
            return;
        }
        self.leave_folder(&dragged.server);
        match self.folder_of(&target) {
            Some(f) => self.vault.folders[f].servers.push(dragged.server.clone()),
            None => self.vault.folders.push(Folder {
                name: String::new(),
                color: 0,
                servers: vec![target.clone(), dragged.server.clone()],
                open: true,
            }),
        }
        let after = self.index_of(&target).and_then(|ix| self.accounts.get(ix + 1)).map(|a| a.server.clone());
        self.place(&dragged.server, after.as_deref());
        self.save();
        cx.notify();
    }

    pub fn toggle_folder(&mut self, folder: usize, cx: &mut Context<Self>) {
        if let Some(f) = self.vault.folders.get_mut(folder) {
            f.open = !f.open;
            self.save();
            cx.notify();
        }
    }

    pub fn ungroup(&mut self, folder: usize, cx: &mut Context<Self>) {
        if folder < self.vault.folders.len() {
            self.vault.folders.remove(folder);
            self.save();
            cx.notify();
        }
    }

    pub fn set_folder(&mut self, folder: usize, name: Option<String>, color: Option<i64>, cx: &mut Context<Self>) {
        if let Some(f) = self.vault.folders.get_mut(folder) {
            if let Some(name) = name {
                f.name = name.trim().chars().take(40).collect();
            }
            if let Some(color) = color {
                f.color = color;
            }
            self.save();
            cx.notify();
        }
    }

    /// A thin strip above a server (or at the rail's end) that takes a drop.
    pub fn gap(&self, p: &Palette, before: Option<String>, cx: &mut Context<Self>) -> Stateful<Div> {
        let key = before.clone().unwrap_or_else(|| "end".into());
        let line = p.accent;
        div()
            .id(gpui_kit::SharedString::from(format!("rail-gap-{key}")))
            .h(px(8.))
            .mx(px(14.))
            .flex_none()
            .rounded_full()
            .drag_over::<DraggedServer>(move |s, _, _, _| s.bg(line))
            .on_drop(cx.listener(move |this, d: &DraggedServer, _, cx| this.drop_before(d, before.clone(), cx)))
    }

    pub fn folder_color(&self, p: &Palette, folder: &Folder) -> gpui_kit::Hsla {
        if folder.color == 0 { p.accent } else { gpui_kit::rgb(folder.color as u32).into() }
    }

    /// A closed folder: up to four of its servers' faces, small, on its color.
    pub fn folder_face(&self, p: &Palette, folder: &Folder, entries: &[Entry]) -> Div {
        let faces = entries
            .iter()
            .filter(|e| folder.servers.contains(&e.server))
            .take(4)
            .map(|e| face(&e.label, &e.server, e.icon.clone(), 18., 6.).into_any_element());
        div()
            .size(px(44.))
            .rounded(px(14.))
            .bg(self.folder_color(p, folder).opacity(0.25))
            .p(px(3.))
            .flex()
            .flex_wrap()
            .gap(px(2.))
            .children(faces.collect::<Vec<AnyElement>>())
    }

    /// The open folder's head: a folder glyph in its color.
    pub fn folder_head(&self, p: &Palette, folder: &Folder) -> Div {
        div().size(px(44.)).rounded(px(14.)).flex().items_center().justify_center().child(icon(
            "folder",
            24.,
            self.folder_color(p, folder),
        ))
    }
}
