//! Server settings for moderators: Members (everyone, searched and
//! filtered by role, with when they joined, and pruning the quiet), Bans
//! (with Unban), and the Audit Log (who did what, newest first). Each shows
//! to those whose permissions the server gave (perms).

use flaq_core::models::User;
use flaq_core::moderation::{self, AuditEntry, Ban};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Entity, FontWeight, div};

use crate::io::io;
use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_frame::hint;
use crate::ui::{avatar, chip, ghost, text_box};
use crate::zoom::px;

/// What these sections fetched and chose.
#[derive(Default)]
pub struct State {
    pub perms: i64,
    pub search: Option<Entity<InputState>>,
    pub role: Option<i64>,
    pub bans: Option<Vec<Ban>>,
    pub audit: Option<(Vec<AuditEntry>, bool)>,
    pub prune_count: Option<(i64, i64)>,
}

/// What an audit entry's action reads as.
fn action_words(action: &str) -> String {
    match action {
        "member.kick" => tr!("kicked"),
        "member.ban" => tr!("banned"),
        "member.unban" => tr!("unbanned"),
        "member.timeout" => tr!("timed out"),
        "member.prune" => tr!("pruned members"),
        "member.roles" => tr!("changed the roles of"),
        "role.create" => tr!("created a role"),
        "role.update" => tr!("changed a role"),
        "role.delete" => tr!("deleted a role"),
        "server.owner" => tr!("handed the server to"),
        "channel.rename" => tr!("renamed a channel"),
        "channel.slowmode" => tr!("set slowmode"),
        "emoji.create" => tr!("added an emoji"),
        "emoji.delete" => tr!("removed an emoji"),
        "invite.create" => tr!("made an invite"),
        "invite.revoke" => tr!("revoked an invite"),
        "invite.vanity" => tr!("set the vanity code"),
        "automod.create" | "automod.update" | "automod.delete" => tr!("changed AutoMod"),
        "event.create" => tr!("created an event"),
        "event.update" => tr!("changed an event"),
        "event.delete" => tr!("cancelled an event"),
        "server.community" => tr!("changed the community settings"),
        other => other.to_owned(),
    }
}

impl Settings {
    pub fn may(&self, name: &str) -> bool {
        self.me.is_admin || flaq_core::roles::has(self.moderation.perms, name)
    }

    fn name_of(&self, id: Option<i64>) -> String {
        id.and_then(|id| self.people.iter().find(|u| u.id == id))
            .map_or_else(|| tr!("Someone"), |u| u.display_name.clone())
    }

    pub fn load_bans(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move { moderation::bans(&client).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(list) => this.moderation.bans = Some(list),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_audit(&mut self, more: bool, cx: &mut Context<Self>) {
        let before = if more { self.moderation.audit.as_ref().and_then(|(e, _)| e.last()).map(|e| e.id) } else { None };
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move { moderation::audit(&client, before).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok((entries, more)) => match (&mut this.moderation.audit, before) {
                        (Some((have, more_now)), Some(_)) => {
                            have.extend(entries);
                            *more_now = more;
                        }
                        _ => this.moderation.audit = Some((entries, more)),
                    },
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn member_row(&self, p: &Palette, u: &User, cx: &mut Context<Self>) -> Div {
        let joined = u.joined_at.as_deref().and_then(crate::time::parse).map(|t| t.format("%b %-d, %Y").to_string());
        let roles: Vec<_> = self
            .roles
            .iter()
            .flatten()
            .filter(|r| u.role_ids.contains(&r.id))
            .map(|r| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .px(px(7.))
                    .py(px(2.))
                    .rounded(px(6.))
                    .bg(p.field)
                    .text_size(px(12.))
                    .child(crate::settings_roles::dot(p, r.color).size(px(9.)))
                    .child(r.name.clone())
            })
            .collect();
        let timed =
            u.timeout_until.is_some().then(|| div().text_size(px(12.)).text_color(p.danger).child(tr!("Timed out")));
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(9.))
            .border_b_1()
            .border_color(p.line)
            .child(avatar(Some(u), u.id, 32., cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(180.))
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(u.display_name.clone()),
                    )
                    .child(div().text_size(px(12.5)).text_color(p.muted).child(format!("@{}", u.handle))),
            )
            .child(div().flex_1().flex().flex_wrap().gap(px(4.)).children(roles).children(timed))
            .children(joined.map(|j| div().text_size(px(12.5)).text_color(p.muted).child(j)))
    }

    pub fn members_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let typed =
            self.moderation.search.as_ref().map(|s| s.read(cx).value().trim().to_lowercase()).unwrap_or_default();
        let role = self.moderation.role;
        let mut people: Vec<&User> = self
            .people
            .iter()
            .filter(|u| u.is_active)
            .filter(|u| typed.is_empty() || u.display_name.to_lowercase().contains(&typed) || u.handle.contains(&typed))
            .filter(|u| role.is_none_or(|r| u.role_ids.contains(&r)))
            .collect();
        people.sort_by_key(|u| u.display_name.to_lowercase());
        let filters: Vec<_> = std::iter::once((None, tr!("Everyone")))
            .chain(self.roles.iter().flatten().filter(|r| !r.everyone).map(|r| (Some(r.id), r.name.clone())))
            .map(|(id, name)| {
                chip(p, ("member-role", id.unwrap_or(0) as u64), role == id, name).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.moderation.role = id;
                        cx.notify();
                    },
                ))
            })
            .collect();
        let prune = self.may("kick_members").then(|| self.prune_part(p, cx));
        let rows: Vec<_> = people.into_iter().map(|u| self.member_row(p, u, cx)).collect();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(self.moderation.search.as_ref().map(|s| text_box(p, s)))
            .child(div().flex().flex_wrap().gap(px(6.)).children(filters))
            .child(hint(p, tr!("Right-click someone in a member list to time them out, kick or ban them.")))
            .child(div().flex().flex_col().children(rows))
            .children(prune)
    }

    fn prune_part(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let counted = self.moderation.prune_count;
        let button = |days: i64, cx: &mut Context<Self>| {
            let label = match counted {
                Some((d, n)) if d == days => trn!("Remove {n} member", "Remove {n} members", n),
                _ => trn!("Inactive for {n} day", "Inactive for {n} days", days),
            };
            ghost(p, ("prune", days as u64), label).on_click(cx.listener(move |this, _, _, cx| this.prune(days, cx)))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .pt(px(12.))
            .child(crate::ui::label(p, tr!("Prune")))
            .child(hint(
                p,
                tr!("Kicks everyone with no role who hasn't posted in that time. A first click counts them."),
            ))
            .child(div().flex().gap(px(8.)).child(button(7, cx)).child(button(30, cx)))
    }

    fn prune(&mut self, days: i64, cx: &mut Context<Self>) {
        let dry = self.moderation.prune_count.is_none_or(|(d, _)| d != days);
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move { moderation::prune(&client, days, dry).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(n) if dry => this.moderation.prune_count = Some((days, n)),
                    Ok(n) => {
                        this.moderation.prune_count = None;
                        this.notice = Some(trn!("Removed {n} member.", "Removed {n} members.", n));
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn bans_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let Some(bans) = &self.moderation.bans else { return div().text_color(p.muted).child(tr!("Loading…")) };
        if bans.is_empty() {
            return div().text_color(p.muted).child(tr!("No one is banned."));
        }
        let rows = bans.iter().map(|b| {
            let id = b.user_id;
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(10.))
                .border_b_1()
                .border_color(p.line)
                .child(
                    div()
                        .w(px(180.))
                        .text_size(px(14.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.name_of(Some(id))),
                )
                .child(div().flex_1().text_size(px(13.5)).text_color(p.muted).child(b.reason.clone()))
                .child(ghost(p, ("unban", id as u64), tr!("Unban")).on_click(cx.listener(move |this, _, _, cx| {
                    let client = this.client.clone();
                    cx.spawn(async move |this, cx| {
                        let _ = io(async move { moderation::unban(&client, id).await }).await;
                        let _ = this.update(cx, |this, cx| this.load_bans(cx));
                    })
                    .detach();
                })))
        });
        div().flex().flex_col().children(rows.collect::<Vec<_>>())
    }

    pub fn audit_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let Some((entries, more)) = &self.moderation.audit else {
            return div().text_color(p.muted).child(tr!("Loading…"));
        };
        let rows = entries.iter().map(|e| {
            let target = match e.target_type.as_str() {
                "user" => self.name_of(e.target_id),
                _ => e.details.get("name").and_then(|n| n.as_str()).map(str::to_owned).unwrap_or_default(),
            };
            let reason = e.details.get("reason").and_then(|r| r.as_str()).map(|r| tr!("Reason: {reason}", reason = r));
            let when = crate::time::parse(&e.created_at).map(|t| crate::time::ago(&t)).unwrap_or_default();
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .py(px(10.))
                .border_b_1()
                .border_color(p.line)
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .text_size(px(14.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(self.name_of(e.user_id)))
                        .child(action_words(&e.action))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(target))
                        .child(div().flex_1())
                        .child(div().text_size(px(12.5)).text_color(p.muted).child(when)),
                )
                .children(reason.map(|r| div().text_size(px(13.)).text_color(p.muted).child(r)))
        });
        let older = more.then(|| {
            ghost(p, "audit-more", tr!("Older")).on_click(cx.listener(|this, _, _, cx| this.load_audit(true, cx)))
        });
        div()
            .flex()
            .flex_col()
            .when(entries.is_empty(), |d| d.child(div().text_color(p.muted).child(tr!("Nothing yet."))))
            .children(rows.collect::<Vec<_>>())
            .children(older)
    }
}
