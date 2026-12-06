//! The quick switcher (Ctrl+K): type part of a conversation's name, then
//! Enter, or Up and Down to choose among the matches. With nothing typed it
//! lists the unread ones first, then the rest, newest first. And the sheet of
//! keyboard shortcuts (Ctrl+/).

use flaq_core::models::Conversation;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AppContext, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, Subscription, Window, div,
};

use crate::dialog::{DialogEvent, closer, frame, keep_focus};
use crate::palette::{Palette, palette};
use crate::ui::{clickable, field, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

const SHOWN: usize = 9;

/// One conversation to go to: it, as the sidebar names it, and its unread count.
#[derive(Clone)]
pub struct Place {
    pub conv: Conversation,
    pub title: String,
}

/// The places whose name has `query` in it, those starting with it first.
pub fn matching<'a>(places: &'a [Place], query: &str, most: usize) -> Vec<&'a Place> {
    let q = query.trim().trim_start_matches(['#', '@']).to_lowercase();
    let mut found: Vec<&Place> = places.iter().filter(|p| p.title.to_lowercase().contains(&q)).collect();
    found.sort_by_key(|p| !p.title.to_lowercase().starts_with(&q));
    found.truncate(most);
    found
}

/// A place as a row: its icon, its name, bold while unread, and its mentions.
pub fn place_row(p: &Palette, id: impl Into<gpui_kit::ElementId>, place: &Place) -> gpui_kit::Stateful<Div> {
    let c = &place.conv;
    let glyph = match c.kind.as_str() {
        "private" => "lock",
        "channel" => "hash",
        _ => "message",
    };
    clickable(div().id(id), p.hover)
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(10.))
        .child(icon(glyph, 18., p.muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(15.))
                .font_weight(if c.unread > 0 { FontWeight::BOLD } else { FontWeight::MEDIUM })
                .text_color(if c.unread > 0 { p.ink } else { p.muted })
                .child(place.title.clone()),
        )
        .when(c.mentions > 0, |d| {
            d.child(
                div()
                    .px(px(6.))
                    .rounded_full()
                    .bg(p.accent_fill)
                    .text_color(p.accent_ink)
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .child(c.mentions.to_string()),
            )
        })
}

pub struct Switcher {
    places: Vec<Place>,
    query: Entity<InputState>,
    /// The match Enter opens.
    chosen: usize,
    focus: FocusHandle,
    _sub: Subscription,
}

impl EventEmitter<DialogEvent> for Switcher {}

impl Switcher {
    pub fn new(places: Vec<Place>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Where would you like to go?")));
        let sub = cx.subscribe_in(&query, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => this.go(this.chosen, cx),
            InputEvent::Change => {
                this.chosen = 0;
                cx.notify();
            }
            _ => {}
        });
        query.update(cx, |q, cx| q.focus(window, cx));
        Self { places, query, chosen: 0, focus: cx.focus_handle(), _sub: sub }
    }

    fn matches(&self, cx: &gpui_kit::App) -> Vec<&Place> {
        matching(&self.places, &self.query.read(cx).value(), SHOWN)
    }

    fn go(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(place) = self.matches(cx).get(ix) {
            cx.emit(DialogEvent::Open(Box::new(place.conv.clone())));
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.matches(cx).len();
        if n > 0 {
            self.chosen = (self.chosen as isize + by).rem_euclid(n as isize) as usize;
            cx.notify();
        }
    }

    fn row(&self, p: &Palette, ix: usize, place: &Place, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        place_row(p, ("switch", ix as u64), place)
            .when(ix == self.chosen, |d| d.bg(p.selected))
            .on_click(cx.listener(move |this, _, _, cx| this.go(ix, cx)))
            .into_any_element()
    }
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let found: Vec<Place> = self.matches(cx).into_iter().cloned().collect();
        let mut rows = Vec::with_capacity(found.len());
        for (ix, place) in found.iter().enumerate() {
            rows.push(self.row(&p, ix, place, cx));
        }
        let empty = found.is_empty().then(|| {
            div().py(px(14.)).text_size(px(14.)).text_color(p.muted).child(tr!("Nothing here has that name."))
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| match ev.keystroke.key.as_str() {
                "up" => {
                    this.step(-1, cx);
                    cx.stop_propagation();
                }
                "down" => {
                    this.step(1, cx);
                    cx.stop_propagation();
                }
                _ => {}
            }))
            .child(field(&p, tr!("Go to"), &self.query))
            .child(div().flex().flex_col().gap(px(2.)).children(rows).children(empty));
        frame(tr!("Switch conversations"), &self.focus, closer(cx), body)
    }
}

/// The keyboard shortcuts, as the sheet lists them: keys and what they do.
fn shortcuts() -> Vec<(&'static str, String)> {
    vec![
        ("Ctrl K", tr!("Switch to another conversation")),
        ("Alt ↑/↓", tr!("The conversation above or below")),
        ("Alt Shift ↑/↓", tr!("The unread conversation above or below")),
        ("Enter", tr!("Send")),
        ("Shift Enter", tr!("A new line")),
        ("↑", tr!("Edit your last message, in an empty message box")),
        ("Escape", tr!("Close a dialog or menu")),
        ("Ctrl /", tr!("These shortcuts")),
    ]
}

pub struct Shortcuts {
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for Shortcuts {}

impl Shortcuts {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self { focus }
    }
}

fn keys(p: &Palette, keys: &str) -> Div {
    div().flex().flex_none().gap(px(4.)).children(keys.split("  ").map(|combo| {
        div().flex().gap(px(3.)).children(combo.split(' ').map(|k| {
            div()
                .px(px(7.))
                .py(px(2.))
                .rounded(px(6.))
                .bg(p.field)
                .border_1()
                .border_color(p.line_strong)
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.ink)
                .child(k.to_owned())
        }))
    }))
}

impl Render for Shortcuts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let rows = shortcuts().into_iter().map(|(k, what)| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .py(px(9.))
                .border_b_1()
                .border_color(p.line)
                .child(div().flex_1().min_w_0().text_size(px(14.)).text_color(p.ink).child(what))
                .child(keys(&p, k))
        });
        frame(tr!("Keyboard shortcuts"), &self.focus, closer(cx), div().flex().flex_col().children(rows))
    }
}

impl Workspace {
    /// Every conversation in the sidebar, unread first, then by what was said last.
    pub fn places(&self) -> Vec<Place> {
        let (channels, dms) = self.sidebar_order();
        let mut places: Vec<Place> =
            channels.into_iter().chain(dms).map(|c| Place { conv: c.clone(), title: self.title(c) }).collect();
        places.sort_by(|a, b| {
            (b.conv.unread > 0).cmp(&(a.conv.unread > 0)).then(b.conv.last_message_at.cmp(&a.conv.last_message_at))
        });
        places
    }

    pub fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let places = self.places();
        let view = cx.new(|cx| Switcher::new(places, window, cx));
        self.show_dialog(view, window, cx);
    }

    pub fn open_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| Shortcuts::new(window, cx));
        self.show_dialog(view, window, cx);
    }

    /// The conversation above or below in the sidebar; with `unread`, the
    /// next one with something unread.
    pub fn step_conversation(&mut self, down: bool, unread: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (channels, dms) = self.sidebar_order();
        let order: Vec<(i64, bool)> = channels.into_iter().chain(dms).map(|c| (c.id, c.unread > 0)).collect();
        let Some(at) = self.active.and_then(|id| order.iter().position(|(c, _)| *c == id)) else { return };
        let n = order.len();
        let next = (1..n)
            .map(|k| if down { (at + k) % n } else { (at + n - k) % n })
            .find(|i| !unread || order[*i].1)
            .map(|i| order[i].0);
        if let Some(id) = next {
            self.open(id, window, cx);
        }
    }

    /// The workspace's own keys, seen before the box being typed in.
    pub fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            return;
        }
        let pressed = crate::keybinds::combo(&ev.keystroke);
        let action = crate::keybinds::action_of(&crate::prefs::prefs(cx).keys, &pressed);
        let handled = action.is_some();
        match action {
            Some("switcher") => self.open_switcher(window, cx),
            Some("shortcuts") => self.open_shortcuts(window, cx),
            Some(step @ ("previous" | "next" | "previous_unread" | "next_unread")) => {
                self.step_conversation(step.starts_with("next"), step.ends_with("unread"), window, cx)
            }
            Some("inbox") => {
                let at = gpui_kit::point(window.viewport_size().width - px(24.), px(52.));
                self.open_inbox(at, window, cx)
            }
            Some("search") => self.show_view(crate::views::View::Search, window, cx),
            Some("member_list") => self.toggle_member_list(cx),
            Some("toggle_mute") => crate::call_panel::toggle_mute(cx),
            Some("toggle_deafen") => crate::call_panel::toggle_deafen(cx),
            Some("push_to_talk") => crate::call_panel::push_to_talk(true, cx),
            _ => {}
        }
        if handled {
            cx.stop_propagation();
        }
    }

    /// Letting go of the push-to-talk key closes the microphone.
    pub fn on_key_up(&mut self, ev: &gpui_kit::KeyUpEvent, cx: &mut Context<Self>) {
        let ptt = crate::keybinds::key_of(&crate::prefs::prefs(cx).keys, "push_to_talk").to_owned();
        if ptt.rsplit('-').next() == Some(ev.keystroke.key.as_str()) {
            crate::call_panel::push_to_talk(false, cx);
        }
    }
}
