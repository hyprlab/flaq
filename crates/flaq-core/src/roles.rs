//! Roles and permissions as Discord has them (docs/API.md#roles): the
//! permission bits, and the calls that make, change, order and give roles,
//! and set a category's or channel's overwrites.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::{ApiResult, Client, Method};
use crate::models::{Overwrite, Role};

/// The permissions, in the server's order: bit n is the nth.
pub const NAMES: [&str; 36] = [
    "view_channel",
    "send_messages",
    "send_in_threads",
    "create_threads",
    "attach_files",
    "add_reactions",
    "mention_everyone",
    "read_history",
    "pin_messages",
    "manage_messages",
    "manage_threads",
    "manage_channels",
    "manage_roles",
    "manage_emoji",
    "manage_nicknames",
    "change_nickname",
    "create_invite",
    "kick_members",
    "ban_members",
    "moderate_members",
    "view_audit_log",
    "manage_server",
    "administrator",
    // Added since; a new one goes last, so the bits above keep their meaning.
    "embed_links",
    "manage_webhooks",
    "connect",
    "speak",
    "stream",
    "use_vad",
    "priority_speaker",
    "mute_members",
    "deafen_members",
    "move_members",
    "request_to_speak",
    "use_soundboard",
    "set_voice_channel_status",
];

/// The permissions in the order the settings list them, as Discord does.
pub const SHOWN: [&str; 36] = [
    "view_channel",
    "send_messages",
    "send_in_threads",
    "create_threads",
    "attach_files",
    "embed_links",
    "add_reactions",
    "mention_everyone",
    "read_history",
    "pin_messages",
    "manage_messages",
    "manage_threads",
    "manage_channels",
    "manage_roles",
    "manage_emoji",
    "manage_webhooks",
    "manage_nicknames",
    "change_nickname",
    "create_invite",
    "kick_members",
    "ban_members",
    "moderate_members",
    "connect",
    "speak",
    "stream",
    "use_soundboard",
    "use_vad",
    "priority_speaker",
    "mute_members",
    "deafen_members",
    "move_members",
    "set_voice_channel_status",
    "request_to_speak",
    "view_audit_log",
    "manage_server",
    "administrator",
];

/// A permission's bit, by its name.
pub fn bit(name: &str) -> i64 {
    NAMES.iter().position(|n| *n == name).map_or(0, |i| 1 << i)
}

/// Whether `perms` holds the permission `name`.
pub fn has(perms: i64, name: &str) -> bool {
    perms & bit(name) != 0
}

#[derive(Deserialize)]
struct Roles {
    roles: Vec<Role>,
}

pub async fn list(client: &Client) -> ApiResult<Vec<Role>> {
    Ok(client.get::<Roles>("/api/v1/roles").await?.roles)
}

pub async fn create(client: &Client, name: &str) -> ApiResult<()> {
    client.act(Method::POST, "/api/v1/roles", Some(&json!({"name": name}))).await
}

/// `{name, color, hoist, mentionable, permissions}`, any of them.
pub async fn change(client: &Client, id: i64, fields: &Value) -> ApiResult<()> {
    client.act(Method::PATCH, &format!("/api/v1/roles/{id}"), Some(fields)).await
}

pub async fn remove(client: &Client, id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/roles/{id}"), None).await
}

/// Every role but @everyone, highest first.
pub async fn order(client: &Client, ids: &[i64]) -> ApiResult<()> {
    client.act(Method::PUT, "/api/v1/roles/order", Some(&json!({"role_ids": ids}))).await
}

/// The roles a person holds now.
pub async fn give(client: &Client, user_id: i64, ids: &[i64]) -> ApiResult<()> {
    client.act(Method::PUT, &format!("/api/v1/users/{user_id}/roles"), Some(&json!({"role_ids": ids}))).await
}

/// A category's overwrites, all of them; its channels take them first.
pub async fn set_category_overwrites(client: &Client, category_id: i64, overwrites: &[Overwrite]) -> ApiResult<()> {
    let body = json!({"overwrites": overwrites});
    client.act(Method::PUT, &format!("/api/v1/categories/{category_id}/overwrites"), Some(&body)).await
}

/// A channel's overwrites, all of them.
pub async fn set_overwrites(client: &Client, conv_id: i64, overwrites: &[Overwrite]) -> ApiResult<()> {
    let body = json!({"overwrites": overwrites});
    client.act(Method::PUT, &format!("/api/v1/conversations/{conv_id}/overwrites"), Some(&body)).await
}

#[cfg(test)]
mod tests {
    use super::{NAMES, SHOWN, bit, has};

    #[test]
    fn bits_follow_the_servers_order() {
        assert_eq!(bit("view_channel"), 1);
        assert_eq!(bit("send_messages"), 2);
        assert_eq!(bit("administrator"), 1 << 22);
        assert_eq!(bit("embed_links"), 1 << 23);
        assert_eq!(bit("manage_webhooks"), 1 << 24);
        assert_eq!(bit("connect"), 1 << 25);
        assert_eq!(bit("set_voice_channel_status"), 1 << 35);
        assert!(has(3, "send_messages") && !has(3, "manage_roles"));
    }

    #[test]
    fn the_settings_list_every_permission_once() {
        let (mut shown, mut names) = (SHOWN.to_vec(), NAMES.to_vec());
        shown.sort_unstable();
        names.sort_unstable();
        assert_eq!(shown, names);
    }
}
