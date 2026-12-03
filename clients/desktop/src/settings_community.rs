//! Server settings for the community, for those with Manage Server: the
//! rules (one a line), screening, the verification wait and the welcome;
//! AutoMod's rules (keywords, links, mentions); and Invites (each link's
//! maker, uses and expiry, revoking, making one, and the vanity code).
//! Onboarding's questions are set through the API (docs/API.md#community).

use flaq_core::moderation::{self, Community, Invite, Rule};
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, Entity, FontWeight, Window, div};
use serde_json::json;

use crate::io::io;
use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_frame::hint;
use crate::ui::{chip, field, ghost, label, primary_button, switch, text_box};
use crate::zoom::px;

#[derive(Default)]
pub struct State {
    pub community: Option<Community>,
    pub rules: Option<Entity<TextareaState>>,
    pub welcome: Option<Entity<InputState>>,
    pub automod: Option<Vec<Rule>>,
    pub rule_name: Option<Entity<InputState>>,
    pub rule_words: Option<Entity<InputState>>,
    pub rule_kind: &'static str,
    pub invites: Option<Vec<Invite>>,
    /// A new invite's choices: indexes into DAYS and USES.
    pub invite_days: usize,
    pub invite_uses: usize,
    pub vanity: Option<Entity<InputState>>,
}

/// How long a new invite works, in days (None for never), first the usual.
const DAYS: [(Option<i64>, &str); 4] = [
    (Some(7), tr_noop!("7 days")),
    (Some(1), tr_noop!("1 day")),
    (Some(30), tr_noop!("30 days")),
    (None, tr_noop!("Never")),
];
/// How many may join with it (None for no limit).
const USES: [(Option<i64>, &str); 5] =
    [(None, tr_noop!("No limit")), (Some(1), "1"), (Some(5), "5"), (Some(25), "25"), (Some(100), "100")];

const WAITS: [(i64, &str); 5] = [
    (0, tr_noop!("None")),
    (5, tr_noop!("5 minutes")),
    (10, tr_noop!("10 minutes")),
    (60, tr_noop!("1 hour")),
    (1440, tr_noop!("1 day")),
];

impl Settings {
    /// The community, AutoMod and invites, fetched, with their fields made.
    pub fn load_community(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.community;
        if c.rules.is_none() {
            c.rules = Some(cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 12)));
            c.welcome = Some(cx.new(|cx| InputState::new(window, cx).placeholder(tr!("What this server is about"))));
            c.rule_name = Some(cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Rule name"))));
            c.rule_words = Some(
                cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Words, or domains, separated by commas"))),
            );
            c.vanity = Some(cx.new(|cx| InputState::new(window, cx).placeholder("book-club")));
            c.rule_kind = "keyword";
        }
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let got = io(async move {
                let community: Community = client.get("/api/v1/community").await?;
                let rules = moderation::rules(&client).await.unwrap_or_default();
                let invites = moderation::invites(&client).await.unwrap_or_default();
                Ok::<_, flaq_core::api::ApiError>((community, rules, invites))
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                match got {
                    Ok((community, rules, invites)) => {
                        let s = &mut this.community;
                        let text = community.rules.join("\n");
                        if let Some(r) = &s.rules {
                            r.update(cx, |r, cx| r.set_value(text, window, cx));
                        }
                        if let Some(w) = &s.welcome {
                            let about = community.welcome.description.clone();
                            w.update(cx, |w, cx| w.set_value(about, window, cx));
                        }
                        let questions = community.onboarding.clone();
                        (s.community, s.automod, s.invites) = (Some(community), Some(rules), Some(invites));
                        this.draft_onboarding(&questions, window, cx);
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn put_community(&mut self, fields: serde_json::Value, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move { moderation::set_community(&client, &fields).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(c) => {
                        this.community.community = Some(c);
                        this.notice = Some(tr!("Saved."));
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn community_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let s = &self.community;
        let Some(c) = s.community.clone() else { return div().text_color(p.muted).child(tr!("Loading…")) };
        let waits = WAITS.map(|(minutes, text)| {
            chip(p, ("wait", minutes as u64), c.verification_minutes == minutes, tr_dyn!(text)).on_click(
                cx.listener(move |this, _, _, cx| this.put_community(json!({"verification_minutes": minutes}), cx)),
            )
        });
        let screening = c.screening;
        let save = primary_button(p, "community-save", tr!("Save rules and welcome"), false).on_click(cx.listener(
            |this, _, _, cx| {
                let rules: Vec<String> = this
                    .community
                    .rules
                    .as_ref()
                    .map(|r| r.read(cx).value().to_string())
                    .unwrap_or_default()
                    .lines()
                    .map(str::to_owned)
                    .collect();
                let about = this.community.welcome.as_ref().map(|w| w.read(cx).value().to_string()).unwrap_or_default();
                let channels =
                    this.community.community.as_ref().map(|c| c.welcome.channel_ids.clone()).unwrap_or_default();
                this.put_community(
                    json!({"rules": rules, "welcome": {"description": about, "channel_ids": channels}}),
                    cx,
                );
            },
        ));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .max_w(px(560.))
            .child(label(p, tr!("Rules")))
            .children(s.rules.as_ref().map(|r| crate::ui::text_area(p, r)))
            .child(hint(p, tr!("One rule a line. Members read them from the notice over the composer.")))
            .child(switch(
                p,
                "screening",
                tr!("Members accept the rules before they post"),
                screening,
                cx.listener(move |this, _, _, cx| this.put_community(json!({"screening": !screening}), cx)),
            ))
            .child(label(p, tr!("Verification wait")))
            .child(div().flex().flex_wrap().gap(px(6.)).children(waits))
            .child(hint(p, tr!("How long someone must have been on the server before they post.")))
            .children(s.welcome.as_ref().map(|w| field(p, tr!("Welcome"), w)))
            .child(hint(p, tr!("Shown to new members once, with the onboarding questions.")))
            .child(div().flex().child(save))
            .child(div().h(px(12.)))
            .child(self.onboarding_part(p, cx))
    }

    pub fn automod_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let s = &self.community;
        let Some(rules) = s.automod.clone() else { return div().text_color(p.muted).child(tr!("Loading…")) };
        let rows = rules.iter().map(|r| {
            let (id, on) = (r.id, r.enabled);
            let what = match r.kind.as_str() {
                "mentions" => trn!("At most {n} mention", "At most {n} mentions", r.limit),
                "links" if r.words.is_empty() => tr!("No links"),
                "links" => tr!("Links only to {list}", list = r.words.join(", ")),
                _ if r.words.iter().any(|w| flaq_core::automod::is_hidden(w)) => {
                    trn!("{n} hidden word", "{n} hidden words", r.words.len() as i64)
                }
                _ => r.words.join(", "),
            };
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(10.))
                .border_b_1()
                .border_color(p.line)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(r.name.clone()))
                        .child(div().text_size(px(13.)).text_color(p.muted).truncate().child(what)),
                )
                .child(switch(
                    p,
                    &format!("rule-{id}"),
                    String::new(),
                    on,
                    cx.listener(move |this, _, window, cx| {
                        let client = this.client.clone();
                        this.automod_call(
                            async move { moderation::change_rule(&client, id, &json!({"enabled": !on})).await },
                            window,
                            cx,
                        );
                    }),
                ))
                .child(ghost(p, ("rule-delete", id as u64), tr!("Delete")).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.confirm(
                            tr!("Delete this rule"),
                            tr!("AutoMod stops checking messages against it. This can't be undone."),
                            tr!("Delete"),
                            move |this, window, cx| {
                                let client = this.client.clone();
                                this.automod_call(
                                    async move { moderation::remove_rule(&client, id).await },
                                    window,
                                    cx,
                                );
                            },
                            cx,
                        );
                    },
                )))
        });
        let kinds = [("keyword", tr!("Keywords")), ("links", tr!("Links")), ("mentions", tr!("Mention spam"))].map(
            |(kind, text)| {
                chip(p, kind, s.rule_kind == kind, text).on_click(cx.listener(move |this, _, _, cx| {
                    this.community.rule_kind = kind;
                    cx.notify();
                }))
            },
        );
        let add = primary_button(p, "rule-add", tr!("Add rule"), false)
            .on_click(cx.listener(|this, _, window, cx| this.add_rule(window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .max_w(px(600.))
            .child(hint(p, tr!("Messages are sealed, so each member's app checks keywords and links before sending, and folds away any that slip through. Keywords are hidden once saved: apps can match them but not show them. The server counts mentions itself.")))
            .child(div().flex().flex_col().children(rows.collect::<Vec<_>>()))
            .child(label(p, tr!("New rule")))
            .child(div().flex().gap(px(6.)).children(kinds))
            .children(s.rule_name.as_ref().map(|i| text_box(p, i)))
            .children(s.rule_words.as_ref().map(|i| text_box(p, i)))
            .child(hint(p, tr!("For mention spam, the most mentions a message may have, such as 5. A * at either end of a word matches more letters.")))
            .child(div().flex().child(add))
    }

    fn automod_call(
        &mut self,
        call: impl std::future::Future<Output = flaq_core::api::ApiResult<()>> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let done = io(call).await;
            let _ = this.update_in(cx, |this, window, cx| match done {
                Ok(()) => this.load_community(window, cx),
                Err(err) => {
                    this.error = Some(err.message);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn add_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = &self.community;
        let name = s.rule_name.as_ref().map(|i| i.read(cx).value().trim().to_string()).unwrap_or_default();
        let raw = s.rule_words.as_ref().map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        let kind = s.rule_kind;
        let words: Vec<String> = raw.split(',').map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect();
        let limit = if kind == "mentions" { raw.trim().parse().unwrap_or(5) } else { 0 };
        let (salt, words) = match kind {
            "mentions" => (String::new(), Vec::new()),
            "keyword" => flaq_core::automod::hide(&words),
            _ => (String::new(), words),
        };
        let rule = Rule { name, kind: kind.into(), words, salt, limit, enabled: true, ..Rule::default() };
        let client = self.client.clone();
        self.automod_call(async move { moderation::add_rule(&client, &rule).await }, window, cx);
    }

    pub fn invites_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let s = &self.community;
        let Some(invites) = s.invites.clone() else { return div().text_color(p.muted).child(tr!("Loading…")) };
        let rows = invites.iter().map(|i| {
            let id = i.id;
            let uses = match i.max_uses {
                Some(m) => format!("{} / {m}", i.uses),
                None => i.uses.to_string(),
            };
            let expires = i
                .expires_at
                .as_deref()
                .and_then(crate::time::parse)
                .map_or_else(|| tr!("Never"), |t| t.format("%b %-d").to_string());
            let link = if crate::prefs::streamer() { tr!("Hidden in streamer mode") } else { i.link.clone() };
            let copied = i.link.clone();
            let copy =
                ghost(p, ("invite-copy", id as u64), tr!("Copy")).on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(copied.clone()));
                    this.notice = Some(tr!("Invite link copied."));
                    cx.notify();
                }));
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(10.))
                .border_b_1()
                .border_color(p.line)
                .child(div().flex_1().min_w_0().truncate().text_size(px(13.5)).child(link))
                .child(div().w(px(120.)).text_size(px(13.)).text_color(p.muted).child(self.name_of_maker(i.created_by)))
                .child(div().w(px(60.)).text_size(px(13.)).child(uses))
                .child(div().w(px(70.)).text_size(px(13.)).text_color(p.muted).child(expires))
                .child(copy)
                .child(ghost(p, ("revoke", id as u64), tr!("Revoke")).on_click(cx.listener(move |this, _, _, cx| {
                    this.confirm(
                        tr!("Revoke this invite"),
                        tr!("The link stops working for anyone who hasn't joined with it yet."),
                        tr!("Revoke"),
                        move |this, window, cx| {
                            let client = this.client.clone();
                            this.automod_call(async move { moderation::revoke_invite(&client, id).await }, window, cx);
                        },
                        cx,
                    );
                })))
        });
        let make = primary_button(p, "invite-make", tr!("Make an invite"), false).on_click(cx.listener(
            |this, _, window, cx| {
                let (days, uses) = (DAYS[this.community.invite_days].0, USES[this.community.invite_uses].0);
                let client = this.client.clone();
                this.automod_call(
                    async move { moderation::make_invite(&client, None, days, uses).await.map(|_| ()) },
                    window,
                    cx,
                );
            },
        ));
        let vanity = self.may("manage_server").then(|| {
            let save = ghost(p, "vanity-save", tr!("Save")).on_click(cx.listener(|this, _, window, cx| {
                let code =
                    this.community.vanity.as_ref().map(|v| v.read(cx).value().trim().to_string()).unwrap_or_default();
                let client = this.client.clone();
                this.automod_call(async move { moderation::set_vanity(&client, &code).await }, window, cx);
            }));
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .pt(px(12.))
                .child(label(p, tr!("Vanity code")))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .children(s.vanity.as_ref().map(|v| div().flex_1().child(text_box(p, v))))
                        .child(save),
                )
                .child(hint(p, tr!("A short invite of the server's own that never runs out. Empty removes it.")))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(invites.is_empty(), |d| d.child(div().text_color(p.muted).child(tr!("No invites working now."))))
            .children(rows.collect::<Vec<_>>())
            .children(self.notice.clone().map(|n| hint(p, n)))
            .child(self.invite_choices(p, cx))
            .child(div().flex().pt(px(8.)).child(make))
            .children(vanity)
    }

    /// A new invite's expiry and how many may join with it.
    fn invite_choices(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let (days, uses) = (self.community.invite_days, self.community.invite_uses);
        let days = DAYS.iter().enumerate().map(|(ix, (_, name))| {
            chip(p, ("invite-days", ix as u64), ix == days, tr_dyn!(name)).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.community.invite_days = ix;
                    cx.notify();
                },
            ))
        });
        let uses = USES.iter().enumerate().map(|(ix, (_, name))| {
            chip(p, ("invite-uses", ix as u64), ix == uses, tr_dyn!(name)).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.community.invite_uses = ix;
                    cx.notify();
                },
            ))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pt(px(10.))
            .child(label(p, tr!("Expires after")))
            .child(div().flex().flex_wrap().gap(px(6.)).children(days))
            .child(label(p, tr!("Max uses")))
            .child(div().flex().flex_wrap().gap(px(6.)).children(uses))
    }

    fn name_of_maker(&self, id: Option<i64>) -> String {
        id.and_then(|id| self.people.iter().find(|u| u.id == id)).map_or_else(String::new, |u| u.display_name.clone())
    }
}
