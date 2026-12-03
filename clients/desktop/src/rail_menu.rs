//! Menus on the rail, from a right click, as Discord's: a server's (mark
//! everything there read, its notification settings, its account settings)
//! and a folder's (its name and color, or taking it apart). Each opens
//! beside its place (rail_pop.rs), over a layer that closes it.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AppContext, Context, Div, Entity, KeyDownEvent, MouseButton, Window, anchored, deferred, div,
    point,
};

use crate::app::{FlaqApp, State};
use crate::dialog::on_escape;
use crate::palette::palette;
use crate::settings::Section;
use crate::ui::{clickable, menu_item, menu_panel, text_box};
use crate::workspace::Workspace;
use crate::zoom::px;

/// Where a server menu's settings item goes, in that server's workspace.
type Go = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

impl FlaqApp {
    fn close_rail_menu(&mut self, cx: &mut Context<Self>) {
        if let Some((f, input)) = self.folder_menu.take() {
            let name = input.read(cx).value().to_string();
            self.set_folder(f, Some(name), None, cx);
        }
        self.rail_menu = None;
        cx.notify();
    }

    pub fn open_server_menu(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        (self.rail_menu, self.rail_hover) = (Some(ix), None);
        self.settings_focus.focus(window, cx);
        cx.notify();
    }

    pub fn open_folder_menu(&mut self, f: usize, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.vault.folders.get(f).map(|f| f.name.clone()).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Folder name")).default_value(name));
        cx.subscribe(&input, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.close_rail_menu(cx);
            }
        })
        .detach();
        input.update(cx, |i, cx| i.focus(window, cx));
        (self.folder_menu, self.rail_hover) = (Some((f, input)), None);
        cx.notify();
    }

    fn folder_panel(&self, f: usize, input: &Entity<InputState>, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = palette(cx);
        let now = self.vault.folders.get(f).map(|f| f.color).unwrap_or_default();
        let swatches = crate::rail_folders::FOLDER_COLORS.map(|color| {
            let fill = if color == 0 { p.accent } else { gpui_kit::rgb(color as u32).into() };
            clickable(div().id(("folder-color", color as u64)), p.hover)
                .size(px(26.))
                .rounded_full()
                .bg(fill)
                .border_2()
                .border_color(if now == color { p.ink } else { p.surface })
                .on_click(cx.listener(move |this, _, _, cx| this.set_folder(f, None, Some(color), cx)))
        });
        let remove = menu_item(&p, "folder-remove", "delete", tr!("Remove Folder"), true).on_click(cx.listener(
            move |this, _, _, cx| {
                this.folder_menu = None;
                this.ungroup(f, cx);
            },
        ));
        menu_panel(&p, 250.)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(text_box(&p, input))
            .child(div().flex().gap(px(6.)).children(swatches))
            .child(remove)
    }

    /// A folder's menu, while open.
    pub fn folder_menu(&self, f: usize, cx: &mut Context<Self>) -> Option<Div> {
        let (open, input) = self.folder_menu.as_ref()?;
        (*open == f).then(|| self.escapes(self.folder_panel(f, input, cx), cx))
    }

    /// A server's menu, while open.
    pub fn server_menu(&self, ix: usize, cx: &mut Context<Self>) -> Option<Div> {
        if self.rail_menu != Some(ix) {
            return None;
        }
        let State::Ready(ws) = &self.accounts.get(ix)?.state else { return None };
        let p = palette(cx);
        let ws = ws.clone();
        let read_ws = ws.clone();
        let read = menu_item(&p, "rail-read", "done", tr!("Mark As Read"), false).on_click(cx.listener(
            move |this, _, _, cx| {
                this.close_rail_menu(cx);
                read_ws.update(cx, |ws, cx| ws.mark_many_read(ws.all_mine(), cx));
            },
        ));
        let open = |key: &'static str, glyph: &'static str, text: String, go: Go, cx: &mut Context<Self>| {
            let ws = ws.clone();
            menu_item(&p, key, glyph, text, false).on_click(cx.listener(move |this, _, window, cx| {
                this.close_rail_menu(cx);
                this.select(ix, cx);
                ws.update(cx, |ws, cx| go(ws, window, cx));
            }))
        };
        let notify = open(
            "rail-notify",
            "bell",
            tr!("Notification Settings"),
            |ws, window, cx| ws.open_settings_at(Section::Notifications, window, cx),
            cx,
        );
        let account = open("rail-settings", "account", tr!("Account Settings"), Workspace::open_settings, cx);
        let server = open("rail-server", "settings", tr!("Server Settings"), Workspace::open_server_settings, cx);
        let panel =
            menu_panel(&p, 230.).flex().flex_col().gap(px(2.)).child(read).child(notify).child(account).child(server);
        Some(self.escapes(panel, cx))
    }

    /// Escape closes the menu from inside it too: from its name field.
    fn escapes(&self, panel: Div, cx: &mut Context<Self>) -> Div {
        panel.on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
            if ev.keystroke.key == "escape" {
                this.close_rail_menu(cx);
            }
        }))
    }

    /// While a menu is open: the layer over the window that closes it on a
    /// click anywhere else, and on Escape.
    pub fn render_rail_layer(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.rail_menu.is_none() && self.folder_menu.is_none() {
            return None;
        }
        let size = window.viewport_size();
        let layer = div()
            .w(size.width)
            .h(size.height)
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_rail_menu(cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| this.close_rail_menu(cx)));
        let weak = cx.entity().downgrade();
        let escape = move |_: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |this, cx| this.close_rail_menu(cx));
        };
        let layer = anchored().position(point(px(0.), px(0.))).child(on_escape(layer, &self.settings_focus, escape));
        Some(deferred(layer).with_priority(1).into_any_element())
    }
}
