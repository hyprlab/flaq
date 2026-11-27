//! How settings are drawn (settings.css): a dialog over the app, the rail of
//! sections on the left and the chosen one's pane beside it.

use flaq_core::models::Device;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, KeyDownEvent, Stateful, Window, div, hsla, px, relative};

use crate::palette::{Palette, palette};
use crate::settings::{PERSONAL, Section, Settings};
use crate::sidebar::iconbtn;
use crate::time;
use crate::ui::{clickable, field, icon, label, mark, primary_button, unbuilt};

const THEMES: [(&str, &str); 3] = [("light", "Light"), ("dark", "Dark"), ("system", "System")];

fn hint(p: &Palette, text: impl Into<gpui_kit::SharedString>) -> Div {
    div().text_size(px(13.)).text_color(p.muted).child(text.into())
}

/// A small outlined button (buttons.css .btn--ghost .btn--xs).
fn ghost(p: &Palette, id: impl Into<gpui_kit::ElementId>, text: &'static str) -> Stateful<Div> {
    clickable(div().id(id), p.hover)
        .px(px(12.))
        .py(px(6.))
        .rounded(px(9.))
        .border_1()
        .border_color(p.line_strong)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.ink)
        .child(text)
}

impl Settings {
    fn nav(&self, p: &Palette, section: Section, cx: &mut Context<Self>) -> Stateful<Div> {
        let (text, icon_name, built) = section.about();
        let active = self.section == section;
        let row = div()
            .id(text)
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(10.))
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if active { p.ink } else { p.muted })
            .when(active, |d| d.bg(p.selected))
            .child(icon(icon_name, 18., p.muted))
            .child(text);
        if built {
            clickable(row, p.hover).on_click(cx.listener(move |this, _, _, cx| this.show(section, cx)))
        } else {
            unbuilt(row)
        }
    }

    fn rail(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        div()
            .w(px(232.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(16.))
            .bg(p.panel)
            .rounded_tl(px(18.))
            .rounded_bl(px(18.))
            .border_r_1()
            .border_color(p.line)
            .child(div().px(px(10.)).pb(px(14.)).text_size(px(18.)).font_weight(FontWeight::BOLD).child("Settings"))
            .child(div().px(px(10.)).pb(px(4.)).child(label(p, "Personal")))
            .children(PERSONAL.map(|s| self.nav(p, s, cx)))
            .child(div().px(px(10.)).pt(px(16.)).pb(px(4.)).child(label(p, "Server")))
            .child(self.nav(p, Section::Emoji, cx))
            .child(div().flex_1())
            .child(self.nav(p, Section::About, cx))
    }

    fn profile(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let saving = if self.busy { "Saving…" } else { "Save changes" };
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .max_w(px(460.))
            .child(field(p, "FULL NAME", &self.name))
            .child(field(p, "USERNAME", &self.handle))
            .child(field(p, "TITLE", &self.title))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(label(p, "Email"))
                    .child(div().text_size(px(15.)).child(self.me.email.clone().unwrap_or_default()))
                    .child(hint(p, "You sign in with it. It can't be changed here.")),
            )
            .child(
                div().flex().child(
                    primary_button(p, "profile-save", saving, self.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.save_profile(cx))),
                ),
            )
    }

    fn preferences(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let current = self.me.theme.clone().unwrap_or_else(|| "system".into());
        let choices = THEMES.map(|(value, text)| {
            let chosen = current == value;
            clickable(div().id(value), p.hover)
                .px(px(16.))
                .py(px(8.))
                .rounded(px(9.))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if chosen { p.ink } else { p.muted })
                .when(chosen, |d| d.bg(p.selected))
                .on_click(cx.listener(move |this, _, window, cx| this.set_theme(value, window, cx)))
                .child(text)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(label(p, "Theme"))
            .child(div().flex().child(
                div().flex().gap(px(4.)).p(px(4.)).rounded(px(12.)).border_1().border_color(p.line).children(choices),
            ))
            .child(hint(p, "Kept on your account, so your other devices follow it. System follows this computer."))
    }

    fn device(&self, p: &Palette, d: &Device, cx: &mut Context<Self>) -> Div {
        let when = match d.last_used_at.as_deref().and_then(time::parse) {
            Some(t) => format!("Last used {}", time::ago(&t)),
            None => match time::parse(&d.created_at) {
                Some(t) => format!("Signed in {}", time::day(t.date_naive())),
                None => String::new(),
            },
        };
        let id = d.id;
        let name = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(14.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(d.name.clone())
            .when(d.current, |n| n.child(div().text_size(px(12.)).text_color(p.accent).child("This app")));
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(12.))
            .border_b_1()
            .border_color(p.line)
            .child(icon("devices", 20., p.muted))
            .child(div().flex().flex_col().flex_1().min_w_0().gap(px(2.)).child(name).child(hint(p, when)))
            .when(!d.current, |row| {
                row.child(
                    ghost(p, ("sign-out-device", id as u64), "Sign out")
                        .on_click(cx.listener(move |this, _, _, cx| this.sign_out_device(id, cx))),
                )
            })
    }

    fn devices(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let body = match &self.devices {
            None => div().child(hint(p, "Loading…")),
            Some(list) => div().flex().flex_col().children(list.iter().map(|d| self.device(p, d, cx))),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(hint(p, "The apps signed in to your account. Signing one out removes its keys from it."))
            .child(body)
    }

    fn about(&self, p: &Palette) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(mark(44.))
            .child(div().mt(px(8.)).text_size(px(18.)).font_weight(FontWeight::EXTRA_BOLD).child("Flaq for desktop"))
            .child(hint(p, format!("Version {}", env!("CARGO_PKG_VERSION"))))
            .child(hint(p, format!("Signed in to {}", self.client.server())))
            .child(hint(p, "Free software under the GNU AGPL-3.0. Built by Hyprlab."))
    }

    fn pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        match self.section {
            Section::Profile => self.profile(p, cx),
            Section::Preferences => self.preferences(p, cx),
            Section::Devices => self.devices(p, cx),
            _ => self.about(p),
        }
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A click on something that can't take focus leaves none; Escape
        // still has to reach the dialog.
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        let p = palette(cx);
        let error = self.error.clone().map(|e| div().pb(px(12.)).text_size(px(13.5)).text_color(p.danger).child(e));
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(58.))
            .px(px(20.))
            .border_b_1()
            .border_color(p.line)
            .child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).child(self.section.about().0))
            .child(
                clickable(iconbtn(&p, "settings-close", "close", 20.), p.hover)
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            );
        let body = div()
            .id("settings-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(28.))
            .py(px(22.))
            .children(error)
            .child(self.pane(&p, cx));
        let card = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    this.close(cx);
                }
            }))
            .w(px(880.))
            .h(px(620.))
            .max_w(relative(0.94))
            .max_h(relative(0.92))
            .flex()
            .rounded(px(18.))
            .overflow_hidden()
            .bg(p.surface)
            .text_color(p.ink)
            .border_1()
            .border_color(p.line)
            .child(self.rail(&p, cx))
            .child(div().flex().flex_col().flex_1().min_w_0().child(head).child(body));
        div()
            .id("settings")
            .occlude()
            .absolute()
            .inset_0()
            .bg(hsla(0., 0., 0., 0.45))
            .flex()
            .items_center()
            .justify_center()
            .child(card)
    }
}
