//! The app's own settings, from the gear at the foot of the server rail:
//! its theme, the servers it's signed in to, the Flaq Connects it looks
//! names up on (app_connects.rs), and its version. A server's
//! settings (your profile and devices on it) are Account settings, in the
//! menu from your name in its sidebar, instead (settings.rs).

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Window, div};

use crate::app::{FlaqApp, State};
use crate::dialog::keep_focus;
use crate::palette::{Palette, palette};
use crate::servers::{face, host};
use crate::settings_frame::{Pane, card, hint, nav_row, rail};
use crate::ui::{clickable, ghost, label, mark, switch};
use crate::zoom::px;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AppSection {
    Appearance,
    Accessibility,
    Notifications,
    Keybinds,
    Language,
    Window,
    Streamer,
    Advanced,
    Servers,
    Connects,
    About,
}

impl AppSection {
    fn about(self) -> (&'static str, &'static str) {
        match self {
            AppSection::Appearance => (tr_noop!("Appearance"), "sliders"),
            AppSection::Accessibility => (tr_noop!("Accessibility"), "eye"),
            AppSection::Notifications => (tr_noop!("Notifications"), "bell"),
            AppSection::Keybinds => (tr_noop!("Keybinds"), "code"),
            AppSection::Language => (tr_noop!("Language"), "message"),
            AppSection::Window => (tr_noop!("Window"), "window-restore"),
            AppSection::Streamer => (tr_noop!("Streamer Mode"), "video"),
            AppSection::Advanced => (tr_noop!("Advanced"), "settings"),
            AppSection::Servers => (tr_noop!("Servers"), "devices"),
            AppSection::Connects => (tr_noop!("Flaq Connect"), "link"),
            AppSection::About => (tr_noop!("About"), "about"),
        }
    }
}

const THEMES: [(&str, &str); 3] =
    [("light", tr_noop!("Light")), ("dark", tr_noop!("Dark")), ("system", tr_noop!("System"))];

impl FlaqApp {
    pub fn open_app_settings(&mut self, section: AppSection, window: &mut Window, cx: &mut Context<Self>) {
        // One settings window at a time: a server's open one gives way.
        if let Some(State::Ready(ws)) = self.accounts.get(self.active).map(|a| &a.state) {
            ws.clone().update(cx, |ws, cx| ws.close_overlay(window, cx));
        }
        self.app_settings = Some(section);
        self.settings_focus.focus(window, cx);
        cx.notify();
    }

    fn close_app_settings(&mut self, cx: &mut Context<Self>) {
        self.app_settings = None;
        cx.notify();
    }

    /// A click on the rail goes where it points, so the settings over the
    /// window (the app's, or the home account's) close; whether any were open.
    pub fn leave_settings(&mut self) -> bool {
        let open = self.app_settings.is_some() || self.home_settings.is_some();
        (self.app_settings, self.home_settings) = (None, None);
        open
    }

    fn set_theme(&mut self, theme: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.vault.theme = theme.to_owned();
        self.save();
        crate::palette::set_preference(theme, window, cx);
        cx.notify();
    }

    fn nav(&self, p: &Palette, section: AppSection, cx: &mut Context<Self>) -> impl IntoElement {
        let (text, icon_name) = section.about();
        clickable(nav_row(p, text, icon_name, self.app_settings == Some(section)), p.hover)
            .on_click(cx.listener(move |this, _, window, cx| this.open_app_settings(section, window, cx)))
    }

    fn appearance(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let current = if self.vault.theme.is_empty() { "system" } else { self.vault.theme.as_str() };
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
                .child(tr_dyn!(text))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(label(p, tr!("Theme")))
            .child(div().flex().child(
                div().flex().gap(px(4.)).p(px(4.)).rounded(px(12.)).border_1().border_color(p.line).children(choices),
            ))
            .child(hint(p, tr!("For every server in this app. System follows this computer.")))
            .child(div().h(px(12.)))
            .child(self.sizes(p, cx))
            .child(div().h(px(12.)))
            .child(label(p, tr!("Chat")))
            .child(self.compact_toggle(p, cx))
            .child(switch(
                p,
                "link-previews",
                tr!("Show link previews"),
                !self.vault.link_previews_off,
                cx.listener(|this, _, _, cx| this.set_link_previews(this.vault.link_previews_off, cx)),
            ))
            .child(hint(
                p,
                tr!("Previews of links in messages. Your app makes them for yours by visiting each page you link, so the people reading never reach it."),
            ))
    }

    fn set_link_previews(&mut self, on: bool, cx: &mut Context<Self>) {
        self.vault.link_previews_off = !on;
        self.save();
        cx.set_global(crate::embeds_ui::LinkPreviews(on));
        cx.refresh_windows();
    }

    fn server_row(&self, p: &Palette, ix: usize, cx: &mut Context<Self>) -> Div {
        let account = &self.accounts[ix];
        let entry = account.entry(cx);
        let status = match &account.state {
            State::Ready(_) => tr!("Connected"),
            State::Opening => tr!("Opening…"),
            State::SignIn(_) => tr!("Signed out. Select it on the left to sign in again."),
            State::Failed(err) => err.clone(),
        };
        let server = account.server.clone();
        let admin = match &account.state {
            State::Ready(ws) if ws.read(cx).me.is_admin => {
                let ws = ws.clone();
                Some(
                    ghost(p, ("admin-server", ix as u64), tr!("Server admin"))
                        .on_click(move |_, _, cx| ws.update(cx, |ws, cx| ws.open_admin(cx))),
                )
            }
            _ => None,
        };
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(12.))
            .border_b_1()
            .border_color(p.line)
            .child(face(&entry.label, &entry.server, entry.icon.clone(), 36., 11.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(entry.label))
                    .child(hint(
                        p,
                        if crate::prefs::streamer() { status } else { format!("{} · {status}", host(&server)) },
                    )),
            )
            .children(admin)
            .child(
                ghost(p, ("sign-out-server", ix as u64), tr!("Sign out"))
                    .on_click(cx.listener(move |this, _, window, cx| this.sign_out_of(&server, window, cx))),
            )
    }

    fn servers(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let rows: Vec<_> = (0..self.accounts.len()).map(|ix| self.server_row(p, ix, cx)).collect();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(self.home_row(p, cx))
            .child(hint(p, tr!("The Flaq servers this app is signed in to, in the rail's order.")))
            .child(div().flex().flex_col().children(rows))
            .child(
                div().pt(px(8.)).flex().child(
                    ghost(p, "settings-add-server", tr!("Add a server"))
                        .on_click(cx.listener(|this, _, window, cx| this.start_adding(window, cx))),
                ),
            )
    }

    /// The account's home, when there is one: where the app signs in once.
    fn home_row(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let home = self.vault.home.as_ref()?;
        let on_rail = self.accounts.iter().any(|a| a.server == home.server);
        let sign_out = (!on_rail).then(|| {
            ghost(p, "sign-out-home", tr!("Sign out"))
                .on_click(cx.listener(|this, _, window, cx| this.sign_out_home(window, cx)))
        });
        // A server on the rail has its own Account settings; a Connect has these.
        let settings = (!on_rail).then(|| {
            ghost(p, "home-account-settings", tr!("Account settings"))
                .on_click(cx.listener(|this, _, window, cx| this.open_home_settings(window, cx)))
        });
        let move_away = ghost(p, "move-home", tr!("Move to another home"))
            .on_click(cx.listener(|this, _, window, cx| this.start_moving(window, cx)));
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .pb(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap(px(2.))
                        .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(home.handle.clone()))
                        .child(hint(p, tr!("Your account: you sign in to it once, and join servers that take it."))),
                )
                .children(settings)
                .child(move_away)
                .children(sign_out),
        )
    }

    fn about_app(&self, p: &Palette) -> Div {
        // Where the app updates itself through WinSparkle (updates.rs).
        let check = crate::updates::available().then(|| {
            div().mt(px(10.)).flex().child(
                crate::ui::ghost(p, "check-updates", tr!("Check for updates"))
                    .on_click(|_, _, _| crate::updates::check_now()),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(mark(44.))
            .child(
                div().mt(px(8.)).text_size(px(18.)).font_weight(FontWeight::EXTRA_BOLD).child(tr!("Flaq for desktop")),
            )
            .child(hint(p, tr!("Version {version}", version = env!("CARGO_PKG_VERSION"))))
            .child(hint(p, tr!("Free software under the GNU AGPL-3.0. Built by Hyprlab.")))
            .children(check)
    }

    /// The app's settings over the whole window, when open.
    pub fn render_app_settings(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let section = self.app_settings?;
        keep_focus(&self.settings_focus, window, cx);
        let p = palette(cx);
        let rail = rail(&p, tr!("App settings"), Some(tr!("For every server")))
            .children(
                [
                    AppSection::Appearance,
                    AppSection::Accessibility,
                    AppSection::Notifications,
                    AppSection::Keybinds,
                    AppSection::Language,
                    AppSection::Window,
                    AppSection::Streamer,
                    AppSection::Advanced,
                    AppSection::Servers,
                ]
                .into_iter()
                .map(|s| self.nav(&p, s, cx).into_any_element())
                .collect::<Vec<_>>(),
            )
            // The Connects the app asks, while Flaq Connect is paused: none.
            .when(flaq_core::reach::CONNECT, |d| d.child(self.nav(&p, AppSection::Connects, cx)))
            .child(div().flex_1())
            .child(self.nav(&p, AppSection::About, cx));
        let body = match section {
            AppSection::Appearance => self.appearance(&p, cx),
            AppSection::Accessibility => self.accessibility_section(&p, cx),
            AppSection::Notifications => self.notifications_section(&p, cx),
            AppSection::Keybinds => self.keybinds_section(&p, cx),
            AppSection::Language => self.language_section(&p, cx),
            AppSection::Window => self.window_section(&p, cx),
            AppSection::Streamer => self.streamer_section(&p, cx),
            AppSection::Advanced => self.advanced_section(&p, cx),
            AppSection::Servers => self.servers(&p, cx),
            AppSection::Connects => self.connects(&p, cx),
            AppSection::About => self.about_app(&p),
        };
        let this = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut gpui_kit::App| {
            let _ = this.update(cx, |this, cx| this.close_app_settings(cx));
        };
        let pane = Pane { title: tr_dyn!(section.about().0), error: None, body };
        Some(card(&p, "app-settings", rail, pane, &self.settings_focus, close))
    }
}
