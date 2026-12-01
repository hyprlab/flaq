//! App settings' sections beyond the theme and servers (app_settings.rs):
//! Notifications, Accessibility, Language, Window, Streamer Mode, Advanced
//! and Keybinds. Each choice is kept in the vault and takes effect at once
//! (prefs.rs).

use flaq_core::vault::Prefs;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, div, px};

use crate::app::FlaqApp;
use crate::palette::Palette;
use crate::settings_frame::hint;
use crate::ui::{clickable, label, switch};

impl FlaqApp {
    /// Changes one preference with `change`, keeps it and applies it.
    pub fn change_prefs(&mut self, change: impl FnOnce(&mut Prefs), cx: &mut Context<Self>) {
        let before = self.vault.prefs.start_at_login;
        change(&mut self.vault.prefs);
        if self.vault.prefs.start_at_login != before
            && let Err(err) = crate::prefs::start_at_login(self.vault.prefs.start_at_login)
        {
            self.vault.prefs.start_at_login = before;
            self.connect_note = Some(err.to_string());
        }
        self.save();
        crate::prefs::set(self.vault.prefs.clone(), cx);
        cx.notify();
    }

    /// A switch for one preference: `words` are its id, name and note.
    fn toggle(
        &self,
        p: &Palette,
        words: (&'static str, String, String),
        get: fn(&Prefs) -> bool,
        flip: fn(&mut Prefs),
        cx: &mut Context<Self>,
    ) -> Div {
        let (id, text, note) = words;
        div()
            .flex()
            .flex_col()
            .pb(px(10.))
            .child(switch(
                p,
                id,
                text,
                get(&self.vault.prefs),
                cx.listener(move |this, _, _, cx| this.change_prefs(flip, cx)),
            ))
            .child(hint(p, note))
    }

    pub fn notifications_section(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .child(self.toggle(
                p,
                (
                    "pref-notifications",
                    tr!("Desktop notifications"),
                    tr!(
                        "New messages that call for you, as each server's settings say. Do not disturb stops them too."
                    ),
                ),
                |s| !s.notifications_off,
                |s| s.notifications_off = !s.notifications_off,
                cx,
            ))
            .child(self.toggle(
                p,
                (
                    "pref-sounds",
                    tr!("Sounds"),
                    tr!("A sound with each notification, and a different one when you are mentioned."),
                ),
                |s| !s.sounds_off,
                |s| s.sounds_off = !s.sounds_off,
                cx,
            ))
    }

    pub fn accessibility_section(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .child(self.toggle(
                p,
                ("pref-motion", tr!("Reduce motion"), tr!("GIFs and animated pictures stay still until opened.")),
                |s| s.reduced_motion,
                |s| s.reduced_motion = !s.reduced_motion,
                cx,
            ))
            .child(self.toggle(
                p,
                (
                    "pref-role-colors",
                    tr!("Show role colors in names"),
                    tr!("Names take the color of their highest role."),
                ),
                |s| !s.role_colors_off,
                |s| s.role_colors_off = !s.role_colors_off,
                cx,
            ))
    }

    pub fn compact_toggle(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        self.toggle(
            p,
            (
                "pref-compact",
                tr!("Compact messages"),
                tr!("More messages on screen: no pictures beside them, and each line starts with its time."),
            ),
            |s| s.compact,
            |s| s.compact = !s.compact,
            cx,
        )
    }

    pub fn language_section(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let current = self.vault.prefs.language.clone();
        let mut choices: Vec<(String, String)> = vec![(String::new(), tr!("The computer's language"))];
        for tag in flaq_i18n::languages("desktop") {
            choices.push((tag.to_owned(), tag.to_owned()));
        }
        if !choices.iter().any(|(t, _)| t == "en") {
            choices.push(("en".into(), "English".into()));
        }
        let rows = choices.into_iter().map(|(tag, name)| {
            let chosen = current == tag;
            let value = tag.clone();
            clickable(div().id(gpui_kit::SharedString::from(format!("lang-{tag}"))), p.hover)
                .px(px(12.))
                .py(px(9.))
                .rounded(px(9.))
                .text_size(px(14.5))
                .font_weight(if chosen { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                .when(chosen, |d| d.bg(p.selected))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let value = value.clone();
                    this.change_prefs(move |s| s.language = value, cx)
                }))
                .child(name)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().flex().flex_col().gap(px(2.)).children(rows))
            .child(hint(p, tr!("English is the only language so far. docs/TRANSLATING.md says how to add one.")))
    }

    pub fn window_section(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let problem = self.connect_note.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e));
        div()
            .flex()
            .flex_col()
            .child(self.toggle(
                p,
                ("pref-login", tr!("Open Flaq when you sign in to this computer"), tr!("Flaq starts with your desktop session, signed in as you left it.")),
                |s| s.start_at_login,
                |s| s.start_at_login = !s.start_at_login,
                cx,
            ))
            .child(self.toggle(
                p,
                ("pref-keep-running", tr!("Minimize instead of closing"), tr!("The window's close button minimizes Flaq, so notifications keep coming. Quit from the system's own menu.")),
                |s| s.keep_running,
                |s| s.keep_running = !s.keep_running,
                cx,
            ))
            .children(problem)
    }

    pub fn streamer_section(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        self.toggle(
            p,
            (
                "pref-streamer",
                tr!("Streamer mode"),
                tr!("Hides email addresses, server addresses and invite links while you share your screen."),
            ),
            |s| s.streamer_mode,
            |s| s.streamer_mode = !s.streamer_mode,
            cx,
        )
    }

    pub fn advanced_section(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        self.toggle(
            p,
            (
                "pref-developer",
                tr!("Developer mode"),
                tr!("Copy ID in the menus of messages, conversations and people, for bots and the API."),
            ),
            |s| s.developer_mode,
            |s| s.developer_mode = !s.developer_mode,
            cx,
        )
    }

    pub fn keybinds_section(&self, p: &Palette) -> Div {
        let keys = [
            ("Ctrl+K", tr!("Find or start a conversation")),
            ("Alt+Up, Alt+Down", tr!("The conversation above or below")),
            ("Alt+Shift+Up, Alt+Shift+Down", tr!("The unread conversation above or below")),
            ("Escape", tr!("Mark the conversation read, or close what is open")),
            ("Up", tr!("Edit your last message, in an empty composer")),
            ("Ctrl+/", tr!("The sheet of shortcuts")),
            ("Enter, Shift+Enter", tr!("Send, or start a new line")),
        ];
        let rows = keys.into_iter().map(|(k, what)| {
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .py(px(9.))
                .border_b_1()
                .border_color(p.line)
                .child(div().flex_1().text_size(px(14.5)).child(what))
                .child(
                    div()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .bg(p.field)
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(k),
                )
        });
        div()
            .flex()
            .flex_col()
            .child(label(p, tr!("Keyboard shortcuts")))
            .children(rows)
            .child(div().pt(px(10.)).child(hint(p, tr!("These keys are the same on Linux and Windows."))))
    }
}
