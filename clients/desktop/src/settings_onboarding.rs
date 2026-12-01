//! Server settings > Community's onboarding editor: up to five questions,
//! each with up to ten answers, and the roles each answer gives. New members
//! answer them once (community_ui.rs); saving sends the whole list.

use flaq_core::moderation::{Choice, Question};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, Entity, FontWeight, Window, div};
use serde_json::json;

use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_frame::hint;
use crate::ui::{chip, ghost, label, primary_button, text_box};
use crate::zoom::px;

/// A question as it is being written.
pub struct Draft {
    pub title: Entity<InputState>,
    pub answers: Vec<(Entity<InputState>, Vec<i64>)>,
}

const MOST_QUESTIONS: usize = 5;
const MOST_ANSWERS: usize = 10;

fn input(value: &str, hint: String, window: &mut Window, cx: &mut Context<Settings>) -> Entity<InputState> {
    let value = value.to_owned();
    cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(value))
}

impl Settings {
    /// The questions as saved, made into drafts.
    pub fn draft_onboarding(&mut self, questions: &[Question], window: &mut Window, cx: &mut Context<Self>) {
        self.onboarding = questions
            .iter()
            .map(|q| Draft {
                title: input(&q.title, tr!("A question, such as What brings you here?"), window, cx),
                answers: q
                    .options
                    .iter()
                    .map(|o| (input(&o.label, tr!("An answer"), window, cx), o.role_ids.clone()))
                    .collect(),
            })
            .collect();
    }

    fn add_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.onboarding.len() < MOST_QUESTIONS {
            let title = input("", tr!("A question, such as What brings you here?"), window, cx);
            let first = input("", tr!("An answer"), window, cx);
            self.onboarding.push(Draft { title, answers: vec![(first, Vec::new())] });
            cx.notify();
        }
    }

    fn save_onboarding(&mut self, cx: &mut Context<Self>) {
        let questions: Vec<Question> = self
            .onboarding
            .iter()
            .enumerate()
            .map(|(n, d)| Question {
                id: n as i64,
                title: d.title.read(cx).value().trim().to_owned(),
                options: d
                    .answers
                    .iter()
                    .enumerate()
                    .map(|(m, (a, roles))| Choice {
                        id: m as i64,
                        label: a.read(cx).value().trim().to_owned(),
                        role_ids: roles.clone(),
                    })
                    .collect(),
            })
            .collect();
        self.put_community(json!({ "onboarding": questions }), cx);
    }

    fn answer_row(&self, p: &Palette, q: usize, a: usize, cx: &mut Context<Self>) -> Div {
        let (field, chosen) = &self.onboarding[q].answers[a];
        let roles: Vec<_> = self
            .roles
            .iter()
            .flatten()
            .filter(|r| !r.everyone)
            .map(|r| {
                let (id, on) = (r.id, chosen.contains(&r.id));
                chip(p, ("ob-role", ((q * 16 + a) as u64) << 32 | id as u64), on, format!("@{}", r.name)).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let roles = &mut this.onboarding[q].answers[a].1;
                        if let Some(at) = roles.iter().position(|r| *r == id) {
                            roles.remove(at);
                        } else {
                            roles.push(id);
                        }
                        cx.notify();
                    }),
                )
            })
            .collect();
        let remove = ghost(p, ("ob-answer-remove", (q * 16 + a) as u64), tr!("Remove")).on_click(cx.listener(
            move |this, _, _, cx| {
                this.onboarding[q].answers.remove(a);
                cx.notify();
            },
        ));
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pl(px(16.))
            .child(div().flex().gap(px(8.)).child(div().flex_1().child(text_box(p, field))).child(remove))
            .child(div().flex().flex_wrap().gap(px(4.)).children(roles))
    }

    pub fn onboarding_part(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let questions: Vec<_> = (0..self.onboarding.len())
            .map(|q| {
                let answers: Vec<_> =
                    (0..self.onboarding[q].answers.len()).map(|a| self.answer_row(p, q, a, cx)).collect();
                let more = (self.onboarding[q].answers.len() < MOST_ANSWERS).then(|| {
                    ghost(p, ("ob-answer-add", q as u64), tr!("Add an answer")).on_click(cx.listener(
                        move |this, _, window, cx| {
                            let field = input("", tr!("An answer"), window, cx);
                            this.onboarding[q].answers.push((field, Vec::new()));
                            cx.notify();
                        },
                    ))
                });
                let drop = ghost(p, ("ob-question-remove", q as u64), tr!("Remove question")).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.onboarding.remove(q);
                        cx.notify();
                    },
                ));
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.line)
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.muted)
                            .child(tr!("Question {n}", n = q + 1)),
                    )
                    .child(text_box(p, &self.onboarding[q].title))
                    .children(answers)
                    .child(div().flex().gap(px(8.)).children(more).child(drop))
            })
            .collect();
        let add = (self.onboarding.len() < MOST_QUESTIONS).then(|| {
            ghost(p, "ob-question-add", tr!("Add a question"))
                .on_click(cx.listener(|this, _, window, cx| this.add_question(window, cx)))
        });
        let save = primary_button(p, "ob-save", tr!("Save onboarding"), false)
            .on_click(cx.listener(|this, _, _, cx| this.save_onboarding(cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(label(p, tr!("Onboarding")))
            .child(hint(p, tr!("New members answer these once; each answer gives the roles chosen under it.")))
            .children(questions)
            .child(div().flex().gap(px(8.)).children(add).child(save))
    }
}
