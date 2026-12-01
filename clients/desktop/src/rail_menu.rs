//! Menus on the rail, from a right click, as Discord's: a server's (mark
//! everything there read, its notification settings, its account settings)
//! and a folder's (its name and color, or taking it apart).

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, AppContext, Context, Entity, MouseButton, Window, anchored, deferred, div, point};

use crate::app::{FlaqApp, State};
use crate::dialog::on_escape;
use crate::palette::palette;
use crate::settings::Section;
use crate::ui::{clickable, menu_item, menu_panel, text_box};
use crate::zoom::px;

impl FlaqApp {
    fn close_rail_menu(&mut self, cx: &mut Context<Self>) {
        if let Some((f, _, input)) = self.folder_menu.take() {
            let name = input.read(cx).value().to_string();
            self.set_folder(f, Some(name), None, cx);
        }
        self.rail_menu = None;
        cx.notify();
    }

    pub fn open_folder_menu(
        &mut self,
        f: usize,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.vault.folders.get(f).map(|f| f.name.clone()).unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Folder name")).default_value(name));
        cx.subscribe(&input, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.close_rail_menu(cx);
            }
        })
        .detach();
        input.update(cx, |i, cx| i.focus(window, cx));
        self.folder_menu = Some((f, at, input));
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

    pub fn render_rail_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some((f, at, input)) = &self.folder_menu {
            let panel = self.folder_panel(*f, input, cx);
            return Some(self.floating(panel, *at, window, cx));
        }
        let (ix, at) = self.rail_menu?;
        let State::Ready(ws) = &self.accounts.get(ix)?.state else { return None };
        let p = palette(cx);
        let ws = ws.clone();
        let (read_ws, notify_ws, settings_ws) = (ws.clone(), ws.clone(), ws);
        let read = menu_item(&p, "rail-read", "done", tr!("Mark As Read"), false).on_click(cx.listener(
            move |this, _, _, cx| {
                this.close_rail_menu(cx);
                read_ws.update(cx, |ws, cx| ws.mark_many_read(ws.all_mine(), cx));
            },
        ));
        let open = |key: &'static str,
                    glyph: &'static str,
                    text: String,
                    section: Section,
                    ws: gpui_kit::Entity<crate::workspace::Workspace>,
                    cx: &mut Context<Self>| {
            menu_item(&p, key, glyph, text, false).on_click(cx.listener(move |this, _, window, cx| {
                this.close_rail_menu(cx);
                this.select(ix, cx);
                ws.update(cx, |ws, cx| ws.open_settings_at(section, window, cx));
            }))
        };
        let notify = open("rail-notify", "bell", tr!("Notification Settings"), Section::Notifications, notify_ws, cx);
        let settings = open("rail-settings", "settings", tr!("Account Settings"), Section::Profile, settings_ws, cx);
        let panel = menu_panel(&p, 230.).flex().flex_col().gap(px(2.)).child(read).child(notify).child(settings);
        Some(self.floating(panel, at, window, cx))
    }

    /// `panel` at `at`, over a layer that closes it on a click elsewhere.
    fn floating(
        &self,
        panel: gpui_kit::Div,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let panel = panel.occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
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
        let both = div()
            .child(anchored().position(point(px(0.), px(0.))).child(layer))
            .child(anchored().position(at).snap_to_window_with_margin(px(8.)).child(panel));
        deferred(on_escape(both, &self.settings_focus, escape)).with_priority(1).into_any_element()
    }
}
