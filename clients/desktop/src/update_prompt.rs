//! The prompt for a new version, as Sparkle shows one (updates.rs): once
//! the update has downloaded and checked out, or, where the app asks before
//! downloading, once one is found. A card over the app says which version
//! and what it changes, and offers to restart into it now; later, when it
//! installs as the app quits; or to skip that version for good.

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, KeyDownEvent, MouseButton, Pixels, Stateful, div, hsla};

use crate::app::FlaqApp;
use crate::motion::{SMOOTH, arrive, fade_in};
use crate::palette::Palette;
use crate::settings_modal::frame;
use crate::ui::{ghost, label, primary_button};
use crate::updates::{self, Note, Step, VERSION};
use crate::zoom::px;

/// The version the prompt is up for, while it is.
fn prompting(cx: &App) -> Option<String> {
    let u = updates::state(cx);
    let found = u.found.as_ref()?;
    if updates::skipped(cx) || u.later.as_ref() == Some(&found.version) {
        return None;
    }
    let up = match u.step {
        Step::Ready | Step::Failed(_) => true,
        Step::Installing => false,
        // Downloading by itself, it waits until there's something to install.
        _ => !updates::background(cx),
    };
    up.then(|| found.version.clone())
}

/// Whether the prompt is up, so another card waits its turn.
pub fn showing(cx: &App) -> bool {
    prompting(cx).is_some()
}

impl FlaqApp {
    /// The prompt over the whole window, whose corners are `corner`.
    pub fn update_prompt(&self, p: &Palette, corner: Pixels, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let version = prompting(cx)?;
        let u = updates::state(cx);
        let step = u.step.clone();
        let notes = u.found.as_ref().map(|f| notes_box(p, &f.notes));
        let (title, line) = if step == Step::Ready {
            (
                tr!("Flaq {version} is ready", version = version.clone()),
                tr!(
                    "You have {mine}. Restart Flaq to finish updating, or it updates the next time you quit.",
                    mine = VERSION
                ),
            )
        } else {
            (
                tr!("A new version of Flaq is out"),
                tr!("Flaq {version} is out, and you have {mine}.", version = version.clone(), mine = VERSION),
            )
        };
        let failed = match &step {
            Step::Failed(why) => Some(div().text_size(px(13.5)).text_color(p.danger).child(why.clone())),
            _ => None,
        };
        let page = updates::notes(&version);
        let whats_new = div()
            .id("update-whats-new")
            .text_size(px(13.5))
            .text_color(p.accent)
            .cursor_pointer()
            .on_click(move |_, _, cx| cx.open_url(&page))
            .child(tr!("Read the full release notes"));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().text_size(px(14.5)).text_color(p.muted).child(line))
            .children(failed)
            .children(notes.flatten())
            .child(whats_new);
        let card = frame(p, title, body, self.prompt_buttons(p, &step, version.clone(), cx))
            .w(px(480.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let layer = div()
            .id("update-prompt")
            .occlude()
            .absolute()
            .inset_0()
            .rounded(corner)
            .bg(hsla(0., 0., 0., 0.45))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| updates::later(version.clone(), cx))
            .child(arrive(card, "update-card", 10., SMOOTH));
        Some(fade_in(layer, "update-prompt-in", SMOOTH))
    }

    /// Skip this version at the left; Later, and restarting or updating.
    fn prompt_buttons(&self, p: &Palette, step: &Step, version: String, cx: &mut Context<Self>) -> Div {
        let side = |id: &'static str, text: String| ghost(p, id, text).h(px(40.)).px(px(16.)).flex().items_center();
        let skipped = version.clone();
        let skip =
            side("update-skip", tr!("Skip this version")).mr_auto().on_click(cx.listener(move |this, _, _, cx| {
                let version = skipped.clone();
                this.change_prefs(move |s| s.skipped_update = version, cx);
                updates::forget(cx);
            }));
        let put_away = version.clone();
        let later = side("update-later", tr!("Later")).on_click(move |_, _, cx| updates::later(put_away.clone(), cx));
        let here = updates::can_install();
        let (word, busy) = match step {
            Step::Ready => (tr!("Restart now"), false),
            Step::Getting(done) => (tr!("Downloading: {done}%", done = *done), true),
            Step::Failed(_) => (tr!("Try again"), false),
            _ if here => (tr!("Update now"), false),
            _ => (tr!("Download it"), false),
        };
        let go = primary_button(p, "update-go", word, busy).on_click(move |_, _, cx| {
            // flaq.dev opens in the browser, and the prompt has done its part.
            if !here {
                updates::later(version.clone(), cx);
            }
            updates::install(cx);
        });
        div().w_full().child(skip).child(later).child(go)
    }

    /// Escape puts the prompt away, as Later does.
    pub fn update_prompt_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(version) = prompting(cx).filter(|_| ev.keystroke.key == "escape") else { return false };
        updates::later(version, cx);
        true
    }
}

/// What the version changes, from its notes on flaq.dev.
fn notes_box(p: &Palette, notes: &[Note]) -> Option<Stateful<Div>> {
    if notes.is_empty() {
        return None;
    }
    let lines = notes.iter().map(|note| match note {
        Note::Heading(text) => label(p, text.clone()).pt(px(4.)),
        Note::Item(text) => div()
            .flex()
            .gap(px(8.))
            .text_size(px(13.5))
            .child(div().flex_none().text_color(p.muted).child("•"))
            .child(div().flex_1().min_w_0().child(item(text))),
    });
    Some(
        div()
            .id("update-notes")
            .max_h(px(240.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.line)
            .bg(p.panel)
            .children(lines),
    )
}

/// A note as the app shows it: "Desktop app:" goes without saying here.
fn item(text: &str) -> String {
    let text = text.strip_prefix("Desktop app: ").unwrap_or(text);
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}
