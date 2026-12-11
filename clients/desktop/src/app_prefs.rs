//! App settings' sections beyond the theme and servers (app_settings.rs):
//! Notifications, Accessibility, Language, Window, Streamer Mode, Advanced
//! and Keybinds. Each choice is kept in the vault and takes effect at once
//! (prefs.rs).

use flaq_core::vault::Prefs;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, div};

use crate::app::FlaqApp;
use crate::palette::Palette;
use crate::settings_frame::hint;
use crate::ui::{clickable, ghost, label, switch};
use crate::zoom::px;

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
        // Downloading updates by itself may just have been allowed.
        crate::updates::get_if_due(cx);
        // Sizes changed: every message list measures its rows again.
        for account in &self.accounts {
            if let crate::app::State::Ready(ws) = &account.state {
                ws.update(cx, |ws, cx| {
                    for t in ws.timelines.values_mut() {
                        t.list.reset(t.rows.len());
                    }
                    cx.notify();
                });
            }
        }
        cx.notify();
    }

    /// A switch for one preference: `words` are its id, name and note.
    pub(crate) fn toggle(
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

    /// Zoom and the chat's text size: a row of sizes each.
    pub fn sizes(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let now = (self.vault.prefs.zoom, self.vault.prefs.chat_size);
        let row = |id: &'static str, all: &[f32], current: f32, chat: bool, cx: &mut Context<Self>| {
            let current = if current == 0.0 { 1.0 } else { current };
            let chips: Vec<_> = all
                .iter()
                .map(|v| {
                    let v = *v;
                    crate::ui::chip(
                        p,
                        (id, (v * 100.) as u64),
                        (current - v).abs() < 0.001,
                        format!("{}%", (v * 100.).round()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_prefs(move |s| if chat { s.chat_size = v } else { s.zoom = v }, cx)
                    }))
                })
                .collect();
            div().flex().flex_wrap().gap(px(6.)).children(chips)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(label(p, tr!("Zoom")))
            .child(row("zoom", &crate::zoom::ZOOMS, now.0, false, cx))
            .child(hint(p, tr!("Everything in the window, larger or smaller.")))
            .child(label(p, tr!("Chat text size")))
            .child(row("chat-size", &crate::zoom::CHAT_SIZES, now.1, true, cx))
            .child(hint(p, tr!("Messages' text alone.")))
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

    /// A key pressed while one is being chosen: kept for that action.
    pub fn capture_key(&mut self, ev: &gpui_kit::KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(action) = self.capturing else { return false };
        if ev.keystroke.key == "escape" {
            self.capturing = None;
        } else if crate::keybinds::usable(&ev.keystroke) {
            let combo = crate::keybinds::combo(&ev.keystroke);
            self.capturing = None;
            self.change_prefs(
                move |s| {
                    s.keys.retain(|_, k| *k != combo);
                    s.keys.insert(action.to_owned(), combo);
                },
                cx,
            );
        }
        cx.notify();
        true
    }

    pub fn keybinds_section(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let chosen = &self.vault.prefs.keys;
        let chip = |text: String| {
            div()
                .px(px(8.))
                .py(px(3.))
                .rounded(px(6.))
                .bg(p.field)
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(text)
        };
        let row = |what: String| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(9.))
                .border_b_1()
                .border_color(p.line)
                .child(div().flex_1().text_size(px(14.5)).child(what))
        };
        let editable: Vec<_> = crate::keybinds::ACTIONS
            .iter()
            .enumerate()
            .map(|(ix, (action, _, what))| {
                let action: &'static str = action;
                let waiting = self.capturing == Some(action);
                let key = if waiting {
                    tr!("Press the new key…")
                } else {
                    crate::keybinds::shown(crate::keybinds::key_of(chosen, action))
                };
                let change = ghost(p, ("key-change", ix as u64), if waiting { tr!("Cancel") } else { tr!("Change") })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.capturing = if this.capturing == Some(action) { None } else { Some(action) };
                        cx.notify();
                    }));
                let reset = chosen.contains_key(action).then(|| {
                    ghost(p, ("key-reset", ix as u64), tr!("Reset")).on_click(cx.listener(move |this, _, _, cx| {
                        this.change_prefs(
                            move |s| {
                                s.keys.remove(action);
                            },
                            cx,
                        )
                    }))
                });
                row(tr_dyn!(what)).child(chip(key)).child(change).children(reset)
            })
            .collect();
        let fixed = [
            ("Escape", tr!("Mark the conversation read, or close what is open")),
            ("Up", tr!("Edit your last message, in an empty composer")),
            ("Enter, Shift+Enter", tr!("Send, or start a new line")),
        ];
        div()
            .flex()
            .flex_col()
            .child(label(p, tr!("Keyboard shortcuts")))
            .children(editable)
            .children(fixed.into_iter().map(|(k, what)| row(what).child(chip(k.to_owned()))))
            .child(div().pt(px(10.)).child(hint(
                p,
                tr!("Change presses the new key, with Ctrl or Alt. These keys are the same on Linux and Windows."),
            )))
    }
}
