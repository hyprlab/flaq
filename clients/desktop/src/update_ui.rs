//! Where the app says there's a newer Flaq (updates.rs): a button at the
//! rail's foot, above the gear, that updates; App settings > About, with
//! what the newest version is, what it changed, and the switch for looking
//! at all; and, over a server's conversations, a notice when the server
//! runs a newer Flaq than the app, whose new features need the newer app.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Stateful, div};

use crate::app::FlaqApp;
use crate::app_settings::AppSection;
use crate::palette::Palette;
use crate::rail_pop::reach;
use crate::servers::{FACE, Marks, button_slot};
use crate::settings_frame::hint;
use crate::ui::{clickable, ghost, icon, primary_button};
use crate::updates::{self, Step, VERSION};
use crate::workspace::Workspace;
use crate::zoom::px;

impl FlaqApp {
    /// The rail's update button, while there's a newer Flaq: it downloads
    /// it, then starts it; after a failure it opens About, which says why.
    pub fn update_slot(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let u = updates::state(cx);
        let version = u.found.as_ref().filter(|_| !updates::skipped(cx))?.version.clone();
        let failed = matches!(u.step, Step::Failed(_));
        let (name, glyph) = match u.step {
            Step::Getting(done) => {
                (tr!("Downloading Flaq {version}: {done}%", version = version, done = done), "loading")
            }
            Step::Ready => (tr!("Restart to finish updating"), "refresh"),
            Step::Installing => (tr!("Installing Flaq {version}", version = version), "loading"),
            Step::Failed(_) => (tr!("The update didn't finish"), "alert"),
            _ => (tr!("Update to Flaq {version}", version = version), "download"),
        };
        let marks = Marks { hovered: self.rail_lit("app-update"), ..Marks::default() };
        let place = button_slot(p, "app-update", marks, p.accent_fill, (glyph, p.accent_ink)).on_click(cx.listener(
            move |this, _, window, cx| {
                if failed {
                    this.open_app_settings(AppSection::About, window, cx);
                } else {
                    updates::install(cx);
                }
            },
        ));
        Some(self.rail_pop(place, "app-update".into(), name, reach(0., FACE), None, cx))
    }

    /// About's part on updates: where they stand, and what to do.
    pub fn about_updates(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        if updates::dev() {
            return div().mt(px(14.)).child(hint(p, tr!("A build between releases, which doesn't look for updates.")));
        }
        let u = updates::state(cx);
        let found = u.found.as_ref().map(|f| f.version.clone());
        let busy = matches!(u.step, Step::Checking | Step::Getting(_) | Step::Installing);
        let (line, action) = status(&u.step, found.as_deref());
        let act =
            action.map(|label| primary_button(p, "update-now", label, busy).on_click(|_, _, cx| updates::install(cx)));
        let notes = found.map(|v| {
            ghost(p, "update-notes", tr!("What's new in {version}", version = v.clone()))
                .on_click(move |_, _, cx| cx.open_url(&updates::notes(&v)))
        });
        let look = (!busy && u.step != Step::Ready)
            .then(|| ghost(p, "check-updates", tr!("Check for updates")).on_click(|_, _, cx| updates::check(cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .mt(px(14.))
            .children((!line.is_empty()).then(|| div().text_size(px(14.)).child(line)))
            .child(div().flex().items_center().gap(px(8.)).children(act).children(notes).children(look))
    }

    /// Whether the app looks for updates, and downloads them by itself.
    pub fn update_prefs(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        if updates::dev() {
            return div();
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .mt(px(14.))
            .child(self.toggle(
                p,
                (
                    "pref-updates",
                    tr!("Look for updates"),
                    tr!("Every few hours the app asks flaq.dev for the newest version. It sends nothing about you or your servers."),
                ),
                |s| !s.updates_off,
                |s| s.updates_off = !s.updates_off,
                cx,
            ))
            .child(self.toggle(
                p,
                (
                    "pref-updates-download",
                    tr!("Download updates automatically"),
                    tr!("A new version downloads in the background, then the app asks to restart. If you don't, it installs when you quit Flaq."),
                ),
                |s| !s.updates_manual,
                |s| s.updates_manual = !s.updates_manual,
                cx,
            ))
    }
}

/// What About says of an update at `step`, and its button's label, if any.
fn status(step: &Step, found: Option<&str>) -> (String, Option<String>) {
    let Some(version) = found else {
        return match step {
            Step::Checking => (tr!("Looking for a newer Flaq…"), None),
            Step::UpToDate => (tr!("Flaq is up to date."), None),
            Step::CheckFailed(why) => (why.clone(), None),
            _ => (String::new(), None),
        };
    };
    match step {
        Step::Getting(done) => (tr!("Downloading Flaq {version}: {done}%", version = version, done = done), None),
        Step::Installing => (tr!("Installing Flaq {version}", version = version), None),
        Step::Ready => (
            tr!("Flaq {version} is downloaded. Restart Flaq to finish updating.", version = version),
            Some(tr!("Restart Flaq")),
        ),
        Step::Failed(why) => (why.clone(), Some(tr!("Try again"))),
        _ if updates::can_install() => (tr!("Flaq {version} is out.", version = version), Some(tr!("Update now"))),
        _ => (
            tr!("Flaq {version} is out. This copy of the app doesn't update itself.", version = version),
            Some(tr!("Download it")),
        ),
    }
}

impl Workspace {
    /// Over the conversations, while the server runs a newer Flaq than
    /// the app: its new features need the newer app. Closed, it stays away
    /// until the server's next version.
    pub fn newer_server_notice(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let version = self.server.version.clone();
        let key = (self.client.server().to_owned(), version.clone());
        let u = updates::state(cx);
        if !updates::newer_than_app(&version) || u.hidden.contains(&key) {
            return None;
        }
        let label = match u.step {
            Step::Getting(done) => format!("{done}%"),
            Step::Ready => tr!("Restart Flaq"),
            _ if u.found.is_some() && updates::can_install() => tr!("Update"),
            _ => tr!("Download"),
        };
        let text = tr!(
            "{server} runs Flaq {version}, and this app is {mine}. Update the app to use everything the server offers.",
            server = self.server.name.clone(),
            version = version,
            mine = VERSION
        );
        let close = clickable(div().id("newer-server-close"), p.hover)
            .size(px(24.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .on_click(move |_, _, cx| updates::hide(key.0.clone(), key.1.clone(), cx))
            .child(icon("close", 14., p.muted));
        Some(
            div()
                .id("newer-server")
                .flex()
                .items_center()
                .gap(px(10.))
                .mx(px(20.))
                .mt(px(10.))
                .px(px(14.))
                .py(px(8.))
                .rounded(px(10.))
                .border_1()
                .border_color(p.line)
                .text_size(px(13.5))
                .child(icon("download", 18., p.accent))
                .child(div().flex_1().min_w_0().child(hint(p, text)))
                .child(ghost(p, "newer-server-update", label).on_click(|_, _, cx| updates::install(cx)))
                .child(close),
        )
    }
}
