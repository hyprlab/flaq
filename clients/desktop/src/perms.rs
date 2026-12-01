//! What you may do here, as the server says (docs/API.md#roles): each
//! conversation carries your permissions in it, and the bootstrap your
//! permissions on the server. A server older than roles says neither, and
//! then an admin may do everything and a channel's owner manage it.

use flaq_core::models::Conversation;
use flaq_core::roles::has;
use gpui_kit::Hsla;

use crate::workspace::Workspace;

impl Workspace {
    /// Whether you may do `name` in `conv`, or on the server with None.
    pub fn can(&self, conv: Option<&Conversation>, name: &str) -> bool {
        if let Some(role) = self.viewing_as {
            return conv.is_some_and(|c| !c.is_channel()) || has(self.as_role(role, conv), name);
        }
        let perms = match conv {
            Some(c) => c.permissions,
            None => self.my_perms,
        };
        match perms {
            Some(bits) => has(bits, name),
            // An older server: what it allowed before roles.
            None if self.me.is_admin => true,
            None => {
                let owner = conv.and_then(|c| c.membership.as_ref()).is_some_and(|m| m.role == "owner");
                match name {
                    "manage_channels" => owner,
                    // Embed Links: an older server leaves previews' pictures unattached.
                    "manage_messages" | "manage_roles" | "manage_emoji" | "embed_links" => false,
                    _ => true,
                }
            }
        }
    }

    /// What someone holding only @everyone and `role` may do, worked out
    /// here as the server would (View Server As Role): their permissions,
    /// then the category's overwrites, then the channel's.
    pub fn as_role(&self, role: i64, conv: Option<&Conversation>) -> i64 {
        let everyone = self.roles.iter().find(|r| r.everyone);
        let held = self.roles.iter().find(|r| r.id == role && !r.everyone);
        let base = everyone.map_or(0, |r| r.permissions) | held.map_or(0, |r| r.permissions);
        let all = (1i64 << flaq_core::roles::NAMES.len()) - 1;
        if has(base, "administrator") {
            return all;
        }
        let Some(c) = conv else { return base };
        let apply = |perms: i64, list: &[flaq_core::models::Overwrite]| {
            let mut perms = perms;
            for o in list.iter().filter(|o| o.role_id.is_some() && o.role_id == everyone.map(|r| r.id)) {
                perms = (perms & !o.deny) | o.allow;
            }
            for o in list.iter().filter(|o| o.role_id == Some(role) && held.is_some()) {
                perms = (perms & !o.deny) | o.allow;
            }
            perms
        };
        let mut perms = base;
        if let Some(cat) = c.category_id.and_then(|id| self.category(id)) {
            perms = apply(perms, &cat.overwrites);
        }
        apply(perms, &c.overwrites)
    }

    /// Stops viewing the server as a role.
    pub fn view_as(&mut self, role: Option<i64>, cx: &mut gpui_kit::Context<Self>) {
        self.viewing_as = role;
        cx.notify();
    }

    /// The color of someone's name: their highest role's that has one.
    pub fn name_color(&self, user_id: i64) -> Option<Hsla> {
        if !crate::prefs::role_colors() {
            return None;
        }
        let held = &self.user(user_id)?.role_ids;
        let top = self.roles.iter().filter(|r| r.color != 0 && held.contains(&r.id)).max_by_key(|r| r.position)?;
        Some(gpui_kit::rgb(top.color as u32).into())
    }

    pub fn reload_roles(&mut self, cx: &mut gpui_kit::Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let Ok(roles) = crate::io::io(async move { flaq_core::roles::list(&client).await }).await else { return };
            let _ = this.update(cx, |this, cx| {
                this.roles = roles;
                cx.notify();
            });
        })
        .detach();
    }
}
