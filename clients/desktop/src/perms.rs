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
