//! A channel's settings > Permissions, as Discord has them: whether it is
//! private, and for each role or person with an overwrite here, every
//! permission set to allow, deny or leave to their roles (the middle). Each
//! change sends the channel's whole list of overwrites (docs/API.md#roles);
//! who may see it, and so who is in it, follows on the server.

use flaq_core::models::{Overwrite, Role, User};
use flaq_core::roles::{self, SHOWN, bit};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, div};

use crate::channel_settings::ChannelSettings;
use crate::io::io;
use crate::palette::Palette;
use crate::settings_frame::hint;
use crate::ui::{clickable, icon, label, switch};
use crate::zoom::px;

/// One of the people or roles a channel's overwrites can name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Role(i64),
    Person(i64),
}

impl Target {
    fn of(o: &Overwrite) -> Option<Target> {
        o.role_id.map(Target::Role).or(o.user_id.map(Target::Person))
    }

    fn blank(self) -> Overwrite {
        match self {
            Target::Role(id) => Overwrite { role_id: Some(id), ..Default::default() },
            Target::Person(id) => Overwrite { user_id: Some(id), ..Default::default() },
        }
    }
}

impl ChannelSettings {
    fn everyone_id(&self) -> Option<i64> {
        self.roles.iter().find(|r| r.everyone).map(|r| r.id)
    }

    fn overwrite_of(&self, target: Target) -> Overwrite {
        self.overwrites.iter().find(|o| Target::of(o) == Some(target)).cloned().unwrap_or_else(|| target.blank())
    }

    /// Sets the target's overwrite, an empty one taken away, and sends them all.
    fn put(&mut self, o: Overwrite, cx: &mut Context<Self>) {
        let target = Target::of(&o);
        self.overwrites.retain(|x| Target::of(x) != target);
        if o.allow != 0 || o.deny != 0 {
            self.overwrites.push(o);
        }
        let (client, id, all, category) = (self.client.clone(), self.conv.id, self.overwrites.clone(), self.category);
        cx.spawn(async move |this, cx| {
            let done = io(async move {
                match category {
                    Some(c) => roles::set_category_overwrites(&client, c, &all).await,
                    None => roles::set_overwrites(&client, id, &all).await,
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(err) = done {
                    this.error = Some(err.message);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Allow, the middle, or deny: one permission for one target.
    fn set(&mut self, target: Target, name: &str, to: i8, cx: &mut Context<Self>) {
        let mut o = self.overwrite_of(target);
        let b = bit(name);
        (o.allow, o.deny) = (o.allow & !b, o.deny & !b);
        match to {
            1 => o.allow |= b,
            -1 => o.deny |= b,
            _ => {}
        }
        self.put(o, cx);
    }

    /// Private: hidden from @everyone and shown to you, or open to all.
    fn set_private(&mut self, private: bool, cx: &mut Context<Self>) {
        let Some(base) = self.everyone_id() else { return };
        self.set(Target::Role(base), "view_channel", if private { -1 } else { 0 }, cx);
        if private {
            self.set(Target::Person(self.me), "view_channel", 1, cx);
        }
    }

    fn target_name(&self, target: Target) -> String {
        match target {
            Target::Role(id) => {
                self.roles.iter().find(|r| r.id == id).map_or_else(|| tr!("A role"), |r| r.name.clone())
            }
            Target::Person(id) => {
                self.people.iter().find(|u| u.id == id).map_or_else(|| tr!("Someone"), |u| u.display_name.clone())
            }
        }
    }

    pub fn permissions_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let base = self.everyone_id();
        let private = base.is_some_and(|b| self.overwrite_of(Target::Role(b)).deny & bit("view_channel") != 0);
        let mut targets: Vec<Target> = base.map(Target::Role).into_iter().collect();
        targets.extend(self.overwrites.iter().filter_map(Target::of).filter(|t| Some(*t) != base.map(Target::Role)));
        let chosen = self.perm_target.filter(|t| targets.contains(t)).or(targets.first().copied());
        let add = self.addable(p, &targets, cx);
        let editor = chosen.map(|t| self.target_editor(t, p, cx));
        let list: Vec<_> = targets
            .iter()
            .map(|t| {
                let on = Some(*t) == chosen;
                let key = match t {
                    Target::Role(id) => format!("target-role-{id}"),
                    Target::Person(id) => format!("target-person-{id}"),
                };
                let t = *t;
                clickable(div().id(gpui_kit::SharedString::from(key)), p.hover)
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(8.))
                    .text_size(px(14.))
                    .when(on, |d| d.bg(p.selected))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.perm_target = Some(t);
                        cx.notify();
                    }))
                    .child(self.target_name(t))
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(switch(p, "channel-private", tr!("Private channel"), private, cx.listener(move |this, _, _, cx| this.set_private(!private, cx))))
            .child(hint(p, tr!("Only the roles and people allowed to view a private channel are in it, and only they hold its keys.")))
            .child(
                div()
                    .flex()
                    .gap(px(18.))
                    .child(div().w(px(190.)).flex_none().flex().flex_col().gap(px(4.)).child(label(p, tr!("Roles and people"))).children(list).child(add))
                    .child(div().flex_1().min_w_0().children(editor)),
            )
    }

    /// Roles and people to add an overwrite for, from the ones without.
    fn addable(&self, p: &Palette, have: &[Target], cx: &mut Context<Self>) -> Div {
        let roles = self
            .roles
            .iter()
            .filter(|r| !r.everyone && !have.contains(&Target::Role(r.id)))
            .map(|r| (Target::Role(r.id), r.name.clone()));
        let people = self
            .people
            .iter()
            .filter(|u| u.is_active && !have.contains(&Target::Person(u.id)))
            .map(|u| (Target::Person(u.id), u.display_name.clone()));
        let rows = roles.chain(people).take(12).enumerate().map(|(n, (t, name))| {
            clickable(div().id(("add-target", n as u64)), p.hover)
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(5.))
                .rounded(px(8.))
                .text_size(px(13.))
                .text_color(p.muted)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.perm_target = Some(t);
                    this.set(t, "view_channel", 1, cx);
                }))
                .child(icon("plus", 14., p.muted))
                .child(name)
        });
        div().flex().flex_col().pt(px(8.)).children(rows)
    }

    fn target_editor(&self, t: Target, p: &Palette, cx: &mut Context<Self>) -> Div {
        let o = self.overwrite_of(t);
        let rows = SHOWN.iter().filter(|n| **n != "administrator").map(|name| {
            let b = bit(name);
            let now: i8 = if o.allow & b != 0 {
                1
            } else if o.deny & b != 0 {
                -1
            } else {
                0
            };
            let choice = |to: i8, glyph: &'static str, cx: &mut Context<Self>| {
                let on = now == to;
                let ink = match (to, on) {
                    (1, true) => p.online,
                    (-1, true) => p.danger,
                    _ => p.faint,
                };
                let key = gpui_kit::SharedString::from(format!("{name}-{to}"));
                clickable(div().id(key), p.hover)
                    .size(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .when(on, |d| d.bg(p.field))
                    .on_click(cx.listener(move |this, _, _, cx| this.set(t, name, to, cx)))
                    .child(icon(glyph, 15., ink))
            };
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .py(px(4.))
                .border_b_1()
                .border_color(p.line)
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .child(crate::settings_roles::title_of(name)),
                )
                .child(choice(-1, "close", cx))
                .child(choice(0, "minus", cx))
                .child(choice(1, "tick", cx))
        });
        div().flex().flex_col().children(rows)
    }
}

/// What the channel's settings need to name roles and people.
pub struct Names {
    pub roles: Vec<Role>,
    pub people: Vec<User>,
    pub me: i64,
}
