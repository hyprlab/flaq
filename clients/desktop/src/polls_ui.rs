//! Polls, as Discord has them: made from the composer's poll button (a
//! question, up to ten answers, how long it runs, and whether several may be
//! chosen), drawn in their message with each answer's share of the votes,
//! and voted on with a click. The words are sealed in the message; the
//! server keeps the votes by answer number (docs/API.md#messages).

use std::collections::HashSet;

use flaq_core::conversation::{Body, Outgoing, PollDraft, PollText, end_poll, vote};
use flaq_core::models::PollInfo;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{
    AppContext, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, Stateful, Window, div, px, relative,
};

use crate::dialog::{DialogEvent, closer, frame, keep_focus};
use crate::palette::{Palette, palette};
use crate::settings_roles::switch;
use crate::timeline::Row;
use crate::ui::{chip, clickable, field, ghost, icon, label, primary_button, text_box, tick_box};
use crate::workspace::Workspace;

const MOST: usize = 10;
/// How long a poll runs, in hours, as Discord offers.
const HOURS: [i64; 6] = [1, 4, 8, 24, 72, 168];

fn hours_label(h: i64) -> String {
    match h {
        1 => tr!("1 hour"),
        4 => tr!("4 hours"),
        8 => tr!("8 hours"),
        24 => tr!("1 day"),
        72 => tr!("3 days"),
        _ => tr!("1 week"),
    }
}

/// The poll the person made, to send.
pub struct PollMade(pub PollDraft);

pub struct PollDialog {
    question: Entity<InputState>,
    answers: Vec<Entity<InputState>>,
    hours: i64,
    multi: bool,
    error: Option<String>,
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for PollDialog {}
impl EventEmitter<PollMade> for PollDialog {}

impl PollDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let question = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("What do you want to ask?")));
        let answers =
            (0..2).map(|_| cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Type your answer")))).collect();
        question.update(cx, |q, cx| q.focus(window, cx));
        Self { question, answers, hours: 24, multi: false, error: None, focus: cx.focus_handle() }
    }

    fn post(&mut self, cx: &mut Context<Self>) {
        let text = |i: &Entity<InputState>| i.read(cx).value().trim().to_owned();
        let question = text(&self.question);
        let answers: Vec<String> = self.answers.iter().map(text).filter(|a| !a.is_empty()).collect();
        if question.is_empty() || answers.is_empty() {
            self.error = Some(tr!("Ask a question and give at least one answer."));
            return cx.notify();
        }
        let draft = PollDraft { text: PollText { question, answers }, multi: self.multi, hours: self.hours };
        cx.emit(PollMade(draft));
    }
}

impl Render for PollDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let several = self.answers.len() > 1;
        let answers = self.answers.iter().enumerate().map(|(ix, a)| {
            div().flex().items_center().gap(px(6.)).child(div().flex_1().child(text_box(&p, a))).when(several, |d| {
                d.child(
                    clickable(div().id(("poll-drop", ix as u64)), p.hover)
                        .p(px(6.))
                        .rounded(px(8.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.answers.remove(ix);
                            cx.notify();
                        }))
                        .child(icon("close", 15., p.muted)),
                )
            })
        });
        let add = (self.answers.len() < MOST).then(|| {
            ghost(&p, "poll-add", tr!("Add another answer")).on_click(cx.listener(|this, _, window, cx| {
                let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Type your answer")));
                input.update(cx, |i, cx| i.focus(window, cx));
                this.answers.push(input);
                cx.notify();
            }))
        });
        let lengths = HOURS.map(|h| {
            chip(&p, ("poll-hours", h as u64), self.hours == h, hours_label(h)).px(px(9.)).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.hours = h;
                    cx.notify();
                },
            ))
        });
        let multi = self.multi;
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(field(&p, tr!("Question"), &self.question))
            .child(label(&p, tr!("Answers")))
            .children(answers)
            .children(add.map(|a| div().flex().child(a)))
            .child(label(&p, tr!("Duration")))
            .child(div().flex().flex_wrap().gap(px(6.)).children(lengths))
            .child(switch(
                &p,
                "poll-multi",
                tr!("Allow multiple answers"),
                multi,
                cx.listener(move |this, _, _, cx| {
                    this.multi = !multi;
                    cx.notify();
                }),
            ))
            .children(self.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e)))
            .child(
                div().flex().justify_end().child(
                    primary_button(&p, "poll-post", tr!("Post"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.post(cx))),
                ),
            );
        frame(&p, tr!("Create a poll"), &self.focus, closer(cx), body)
    }
}

impl Workspace {
    pub fn open_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| PollDialog::new(window, cx));
        let made = cx.subscribe_in(&view, window, |this, _, ev: &PollMade, window, cx| {
            let Some(conv) = this.active else { return };
            let out = Outgoing { text: ev.0.text.question.clone(), poll: Some(ev.0.clone()), ..Outgoing::default() };
            this.send_to(conv, out, flaq_core::conversation::Place::default(), cx);
            this.close_overlay(window, cx);
        });
        made.detach();
        self.show_dialog(view, window, cx);
    }

    fn vote_on(&mut self, message_id: i64, answers: Vec<i64>, cx: &mut Context<Self>) {
        let client = self.client.clone();
        self.run(async move { vote(&client, message_id, &answers).await }, cx);
    }
}

/// What a poll's answers need to be drawn: the votes counted, and yours.
struct Tally {
    id: i64,
    multi: bool,
    ended: bool,
    mine: HashSet<i64>,
    counts: Vec<usize>,
    voters: usize,
}

impl Tally {
    fn of(id: i64, info: &PollInfo, answers: usize, me: i64) -> Self {
        let mine = info.votes.iter().filter(|v| v.user_id == me).map(|v| v.answer).collect();
        let counts = (0..answers as i64).map(|n| info.votes.iter().filter(|v| v.answer == n).count()).collect();
        let voters = info.votes.iter().map(|v| v.user_id).collect::<HashSet<_>>().len();
        Self { id, multi: info.multi, ended: info.ended, mine, counts, voters }
    }

    /// Results show once you've voted, or the poll is over.
    fn shown(&self) -> bool {
        self.ended || !self.mine.is_empty()
    }

    /// Your answers after a click on `n`.
    fn after_click(&self, n: i64) -> Vec<i64> {
        let mut set = if self.multi { self.mine.clone() } else { HashSet::new() };
        if self.mine.contains(&n) {
            set.remove(&n);
        } else {
            set.insert(n);
        }
        let mut list: Vec<i64> = set.into_iter().collect();
        list.sort_unstable();
        list
    }
}

fn answer_row(ws: &Workspace, t: &Tally, n: usize, answer: &str, p: &Palette) -> Stateful<Div> {
    let chosen = t.mine.contains(&(n as i64));
    let count = t.counts[n];
    let share = count as f32 / t.voters.max(1) as f32;
    let (id, next, weak) = (t.id, t.after_click(n as i64), ws.weak.clone());
    div()
        .id(("poll-answer", (id as u64) << 8 | n as u64))
        .relative()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(10.))
        .border_1()
        .border_color(if chosen { p.accent } else { p.line })
        .when(!t.ended, |d| {
            d.cursor_pointer().hover(|s| s.border_color(p.line_strong)).on_click(move |_, _, cx| {
                let next = next.clone();
                let _ = weak.update(cx, |ws, cx| ws.vote_on(id, next, cx));
            })
        })
        .when(t.shown(), |d| d.child(div().absolute().top_0().bottom_0().left_0().w(relative(share)).bg(p.wash)))
        .child(div().relative().child(tick_box(p, chosen, 18., !t.multi)))
        .child(div().relative().flex_1().text_size(px(14.5)).child(answer.to_owned()))
        .when(t.shown(), |d| {
            d.child(
                div()
                    .relative()
                    .flex()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .child(div().text_color(p.muted).child(trn!("{n} vote", "{n} votes", count as i64)))
                    .child(div().font_weight(FontWeight::BOLD).child(format!("{:.0}%", share * 100.))),
            )
        })
}

/// "Poll closed", or how long it has left, as Discord puts it: 23h left.
fn time_left(info: &PollInfo) -> String {
    if info.ended {
        return tr!("Poll closed");
    }
    let Some(end) = info.ends_at.as_deref().and_then(crate::time::parse) else { return String::new() };
    let minutes = (end - chrono::Local::now()).num_minutes().max(1);
    match minutes {
        m if m >= 24 * 60 => tr!("{n}d left", n = m / (24 * 60)),
        m if m >= 60 => tr!("{n}h left", n = m / 60),
        m => tr!("{n}m left", n = m),
    }
}

fn end_button(ws: &Workspace, id: i64, p: &Palette) -> Stateful<Div> {
    let weak = ws.weak.clone();
    clickable(div().id(("poll-end", id as u64)), p.hover)
        .px(px(8.))
        .py(px(3.))
        .rounded(px(7.))
        .text_size(px(12.5))
        .text_color(p.muted)
        .on_click(move |_, _, cx| {
            let _ = weak.update(cx, |ws, cx| {
                let client = ws.client.clone();
                ws.run(async move { end_poll(&client, id).await }, cx);
            });
        })
        .child(tr!("End poll now"))
}

/// A poll in its message: each answer's share, yours marked, a click to vote.
pub fn poll_card(ws: &Workspace, row: &Row, p: &Palette) -> Option<Div> {
    let Body::Text { poll: Some(text), .. } = &row.body else { return None };
    let info = row.m.poll.as_ref()?;
    let t = Tally::of(row.m.id, info, text.answers.len(), ws.me.id);
    let rows = text.answers.iter().enumerate().map(|(n, a)| answer_row(ws, &t, n, a, p));
    let ender = (row.m.user_id == Some(ws.me.id) && !t.ended).then(|| end_button(ws, t.id, p));
    let hint = if t.multi { tr!("Choose any answers") } else { tr!("Choose one answer") };
    let footer = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.5))
        .text_color(p.muted)
        .child(trn!("{n} vote", "{n} votes", t.voters as i64))
        .child("·")
        .child(time_left(info))
        .children(ender);
    Some(
        div()
            .mt(px(6.))
            .max_w(px(480.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(14.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.line)
            .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).child(text.question.clone()))
            .child(div().text_size(px(12.5)).text_color(p.faint).child(hint))
            .children(rows)
            .child(footer),
    )
}
