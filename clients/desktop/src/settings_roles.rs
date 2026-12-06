//! Account settings > Roles, for someone with Manage Roles, laid out as
//! Discord's: the roles, highest first, and the chosen one's editor in three
//! tabs: Display (name, color, shown apart, mentionable), Permissions, and
//! Members. Each change is sent at once; the server checks what you may do
//! (docs/API.md#roles) and every app hears roles.changed.

use flaq_core::models::Role;
use flaq_core::roles::{self, SHOWN, bit, has};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Window, div, rgb};
use serde_json::{Value, json};

use crate::io::io;
use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_frame::hint;
use crate::ui::{avatar, clickable, field, ghost, label, primary_button, switch};
use crate::zoom::px;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum RoleTab {
    #[default]
    Display,
    Permissions,
    Members,
}

/// The colors a role can take: Flaq's, and none.
const COLORS: [i64; 12] =
    [0x5F35F3, 0x3B82F6, 0x0EA5E9, 0x10B981, 0x22C55E, 0xEAB308, 0xF97316, 0xEF4444, 0xEC4899, 0xA855F7, 0x64748B, 0];

/// A permission's name and what it lets someone do, as the settings show it.
fn about(name: &str) -> (String, String) {
    match name {
        "view_channel" => (tr!("View Channels"), tr!("See channels and read their messages.")),
        "send_messages" => (tr!("Send Messages"), tr!("Post in channels.")),
        "send_in_threads" => (tr!("Send Messages in Threads"), tr!("Reply in threads.")),
        "create_threads" => (tr!("Create Threads"), tr!("Start and name threads.")),
        "attach_files" => (tr!("Attach Files"), tr!("Send pictures and files.")),
        "embed_links" => (tr!("Embed Links"), tr!("Show previews of the links they post.")),
        "manage_webhooks" => (tr!("Manage Webhooks"), tr!("Make and delete the webhooks that post into channels.")),
        "add_reactions" => {
            (tr!("Add Reactions"), tr!("React with new emoji; anyone can join a reaction already there."))
        }
        "mention_everyone" => (tr!("Mention @everyone and @here"), tr!("Notify a whole channel at once.")),
        "read_history" => (tr!("Read Message History"), tr!("Read what was said before.")),
        "pin_messages" => (tr!("Pin Messages"), tr!("Pin and unpin messages.")),
        "manage_messages" => (tr!("Manage Messages"), tr!("Delete anyone's messages, and pin them.")),
        "manage_threads" => (tr!("Manage Threads"), tr!("Rename and archive anyone's threads.")),
        "manage_channels" => (tr!("Manage Channels"), tr!("Make, edit, arrange and archive channels and categories.")),
        "manage_roles" => {
            (tr!("Manage Roles"), tr!("Make and give roles below their own, and set channels' permissions."))
        }
        "manage_emoji" => (tr!("Manage Emoji and Stickers"), tr!("Remove anyone's custom emoji and stickers.")),
        "manage_nicknames" => (tr!("Manage Nicknames"), tr!("Change other people's nicknames.")),
        "change_nickname" => (tr!("Change Nickname"), tr!("Change their own nickname.")),
        "create_invite" => (tr!("Create Invite"), tr!("Invite people to the server.")),
        "kick_members" => (tr!("Kick Members"), tr!("Remove people from the server.")),
        "ban_members" => (tr!("Ban Members"), tr!("Remove people for good.")),
        "moderate_members" => (tr!("Time Out Members"), tr!("Stop someone posting for a while.")),
        "view_audit_log" => (tr!("View Audit Log"), tr!("See who changed what on the server.")),
        "manage_server" => (tr!("Manage Server"), tr!("Change the server's name and icon.")),
        "connect" => (tr!("Connect"), tr!("Join voice channels and hear others.")),
        "speak" => (tr!("Speak"), tr!("Talk in voice channels.")),
        "stream" => (tr!("Video"), tr!("Share their camera or their screen in voice channels.")),
        "use_soundboard" => (tr!("Use Soundboard"), tr!("Play sounds from the server's soundboard in voice channels.")),
        "use_vad" => (
            tr!("Use Voice Activity"),
            tr!("Speak in voice channels just by talking. Without it, push to talk is required."),
        ),
        "priority_speaker" => {
            (tr!("Priority Speaker"), tr!("Be heard more easily: others are quieter while they speak."))
        }
        "mute_members" => (tr!("Mute Members"), tr!("Mute others in voice channels, for everyone.")),
        "deafen_members" => (tr!("Deafen Members"), tr!("Deafen others in voice channels, so they hear nothing.")),
        "move_members" => {
            (tr!("Move Members"), tr!("Disconnect others from voice, or move them between voice channels."))
        }
        "set_voice_channel_status" => {
            (tr!("Set Voice Channel Status"), tr!("Set the status of a voice channel they're in."))
        }
        "request_to_speak" => (tr!("Request to Speak"), tr!("Ask to speak in stage channels.")),
        _ => (
            tr!("Administrator"),
            tr!("Every permission, everywhere but channels hidden from them. Give it with care."),
        ),
    }
}

/// A permission's name, as the settings show it.
pub fn title_of(name: &str) -> String {
    about(name).0
}

impl Settings {
    pub fn load_roles(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move { roles::list(&client).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(list) => {
                        if this.role_open.is_none_or(|id| !list.iter().any(|r| r.id == id)) {
                            this.role_open = list.first().map(|r| r.id);
                        }
                        this.roles = Some(list);
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Sends a change, then fetches the roles again.
    fn send_role(
        &mut self,
        request: impl std::future::Future<Output = flaq_core::api::ApiResult<()>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let done = io(request).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(err) = done {
                    this.error = Some(err.message);
                }
                this.load_roles(cx);
            });
        })
        .detach();
    }

    fn patch_role(&mut self, id: i64, fields: Value, cx: &mut Context<Self>) {
        let client = self.client.clone();
        self.send_role(async move { roles::change(&client, id, &fields).await }, cx);
    }

    fn give_role(&mut self, user_id: i64, role_id: i64, on: bool, cx: &mut Context<Self>) {
        let Some(person) = self.people.iter_mut().find(|u| u.id == user_id) else { return };
        person.role_ids.retain(|r| *r != role_id);
        if on {
            person.role_ids.push(role_id);
        }
        let (client, ids) = (self.client.clone(), person.role_ids.clone());
        self.send_role(async move { roles::give(&client, user_id, &ids).await }, cx);
    }

    /// Puts the open role's name in the name box, once per role opened:
    /// on a click, and for the role opened first when Roles loads.
    pub fn fill_role_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.opened() else { return };
        if self.role_named == Some(r.id) {
            return;
        }
        let (id, name) = (r.id, r.name.clone());
        self.role_named = Some(id);
        self.role_name.update(cx, |input, cx| input.set_value(name, window, cx));
    }

    fn opened(&self) -> Option<&Role> {
        self.roles.as_ref()?.iter().find(|r| Some(r.id) == self.role_open)
    }

    pub fn roles_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let list = self.roles.as_deref().unwrap_or_default();
        let editor = self.opened().cloned().map(|r| self.role_editor(&r, p, cx));
        let rows: Vec<_> = list
            .iter()
            .map(|r| {
                let (id, on) = (r.id, Some(r.id) == self.role_open);
                let held = self.people.iter().filter(|u| r.everyone || u.role_ids.contains(&r.id)).count();
                clickable(div().id(("role", id as u64)), p.hover)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(8.))
                    .when(on, |d| d.bg(p.selected))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.role_open = Some(id);
                        this.role_tab = RoleTab::Display;
                        this.fill_role_name(window, cx);
                        cx.notify();
                    }))
                    .child(dot(p, r.color))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).child(r.name.clone()))
                    .child(div().text_size(px(12.)).text_color(p.faint).child(held.to_string()))
            })
            .collect();
        let create =
            primary_button(p, "role-create", tr!("Create Role"), false).on_click(cx.listener(|this, _, _, cx| {
                let client = this.client.clone();
                let name = tr!("new role");
                this.send_role(async move { roles::create(&client, &name).await }, cx);
            }));
        div()
            .flex()
            .gap(px(18.))
            .child(div().w(px(190.)).flex_none().flex().flex_col().gap(px(4.)).child(create).children(rows))
            .child(div().flex_1().min_w_0().children(editor))
    }

    fn role_editor(&self, r: &Role, p: &Palette, cx: &mut Context<Self>) -> Div {
        let tab = |id: &'static str, text: String, which: RoleTab, cx: &mut Context<Self>| {
            let on = self.role_tab == which;
            clickable(div().id(id), p.hover)
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if on { p.ink } else { p.muted })
                .when(on, |d| d.bg(p.selected))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.role_tab = which;
                    cx.notify();
                }))
                .child(text)
        };
        let tabs = div()
            .flex()
            .gap(px(4.))
            .pb(px(12.))
            .child(tab("role-display", tr!("Display"), RoleTab::Display, cx))
            .child(tab("role-perms", tr!("Permissions"), RoleTab::Permissions, cx))
            .when(!r.everyone, |d| d.child(tab("role-members", tr!("Members"), RoleTab::Members, cx)));
        let body = match self.role_tab {
            RoleTab::Display => self.role_display(r, p, cx),
            RoleTab::Permissions => self.role_permissions(r, p, cx),
            RoleTab::Members => self.role_members(r, p, cx),
        };
        div().flex().flex_col().child(tabs).child(body)
    }

    fn role_display(&self, r: &Role, p: &Palette, cx: &mut Context<Self>) -> Div {
        let id = r.id;
        let swatches = COLORS.map(|c| {
            let chosen = r.color == c;
            div()
                .id(("swatch", c as u64))
                .size(px(28.))
                .rounded(px(8.))
                .cursor_pointer()
                .border_2()
                .border_color(if chosen { p.ink } else { p.line })
                .when(c != 0, |d| d.bg(rgb(c as u32)))
                .on_click(cx.listener(move |this, _, _, cx| this.patch_role(id, json!({"color": c}), cx)))
        });
        let name = (!r.everyone).then(|| {
            div()
                .flex()
                .items_end()
                .gap(px(8.))
                .child(div().flex_1().child(field(p, tr!("Role name"), &self.role_name)))
                .child(ghost(p, "role-rename", tr!("Rename")).on_click(cx.listener(move |this, _, _, cx| {
                    let name = this.role_name.read(cx).value().trim().to_owned();
                    this.patch_role(id, json!({"name": name}), cx);
                })))
        });
        let role_name = r.name.clone();
        let delete = (!r.everyone && !r.admin && !r.owner).then(|| {
            ghost(p, "role-delete", tr!("Delete Role")).text_color(p.danger).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.confirm(
                        tr!("Delete {role}", role = role_name.clone()),
                        tr!("Everyone who holds it loses it, with the permissions it gave. This can't be undone."),
                        tr!("Delete"),
                        move |this, _, cx| {
                            let client = this.client.clone();
                            this.send_role(async move { roles::remove(&client, id).await }, cx);
                        },
                        cx,
                    );
                },
            ))
        });
        let view_as = ghost(p, "role-view-as", tr!("View Server As Role"))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(crate::settings::SettingsEvent::ViewAs(id))));
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(div().flex().child(view_as))
            .children(name)
            .when(!r.everyone, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(label(p, tr!("Color")))
                        .child(div().flex().flex_wrap().gap(px(6.)).children(swatches)),
                )
            })
            .when(r.everyone, |d| {
                d.child(hint(
                    p,
                    tr!("Everyone on the server holds @everyone. Its permissions are where everyone starts."),
                ))
            })
            .when(!r.everyone, |d| {
                d.child(switch(
                    p,
                    "role-hoist",
                    tr!("Show its members apart in the member list"),
                    r.hoist,
                    cx.listener(move |this, _, _, cx| {
                        this.patch_role(id, json!({"hoist": !this.opened().is_some_and(|r| r.hoist)}), cx)
                    }),
                ))
                .child(switch(
                    p,
                    "role-mention",
                    tr!("Let anyone @mention this role"),
                    r.mentionable,
                    cx.listener(move |this, _, _, cx| {
                        this.patch_role(id, json!({"mentionable": !this.opened().is_some_and(|r| r.mentionable)}), cx)
                    }),
                ))
            })
            .children(delete.map(|d| div().flex().child(d)))
    }

    fn role_permissions(&self, r: &Role, p: &Palette, cx: &mut Context<Self>) -> Div {
        if r.admin || r.owner {
            return hint(
                p,
                tr!(
                    "Admins have every permission on the server. A private channel stays hidden from them until someone lets them in."
                ),
            );
        }
        let (id, perms) = (r.id, r.permissions);
        let rows = SHOWN.iter().map(|name| {
            let (title, text) = about(name);
            let flip = bit(name);
            switch(
                p,
                name,
                title,
                has(perms, name),
                cx.listener(move |this, _, _, cx| this.patch_role(id, json!({"permissions": perms ^ flip}), cx)),
            )
            .child(div().ml(px(46.)).text_size(px(12.5)).text_color(p.muted).child(text))
        });
        div().flex().flex_col().gap(px(4.)).child(hint(p, tr!("What holding this role lets someone do, on the whole server. A channel's permissions can change it there."))).children(rows)
    }

    fn role_members(&self, r: &Role, p: &Palette, cx: &mut Context<Self>) -> Div {
        let (role, admin, owner) = (r.id, r.admin, r.owner);
        // Only an admin makes or unmakes admins, not themselves and not the
        // owner; Owner moves only when the owner hands the server on.
        let may = !owner && (!admin || self.me.is_admin);
        let rows = self.people.iter().filter(|u| u.is_active).map(|u| {
            let (uid, holds) = (u.id, u.role_ids.contains(&role));
            let may = may && !(admin && (uid == self.me.id || u.is_owner));
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .py(px(6.))
                .child(avatar(Some(u), u.id, 28., cx))
                .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).child(u.display_name.clone()))
                .when(may, |d| {
                    d.child(
                        ghost(
                            p,
                            gpui_kit::SharedString::from(format!("hold-{uid}")),
                            if holds { tr!("Remove") } else { tr!("Add") },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.give_role(uid, role, !holds, cx))),
                    )
                })
        });
        let about = if owner {
            tr!(
                "Whoever owns the server: an admin no other admin can remove. The owner can hand the server to another admin in Server admin > Accounts."
            )
        } else if admin {
            tr!(
                "Whoever holds this role is an admin and runs the server from Server admin. Only an admin can add or remove someone."
            )
        } else {
            tr!("Who holds this role.")
        };
        div().flex().flex_col().child(hint(p, about)).children(rows)
    }
}

/// A role's color, or a ring for a role with none.
pub fn dot(p: &Palette, color: i64) -> Div {
    let d = div().size(px(12.)).flex_none().rounded_full();
    if color == 0 { d.border_1().border_color(p.line_strong) } else { d.bg(rgb(color as u32)) }
}
