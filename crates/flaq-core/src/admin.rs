//! Running a server from the app, for its admins (docs/API.md#administration):
//! what the admin console shows and changes, and the accounts on it. A
//! password an admin sets is turned into the sign-in secret here, as the
//! person's own app would, so the server never sees it.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::{ApiResult, Client, Method};
use crate::models::User;
use crate::session::derive_full;

/// Someone on the server as its admins see them: the profile, and the
/// address they sign in with (`@name@home` for an account from elsewhere).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Person {
    #[serde(flatten)]
    pub user: User,
    pub email: String,
    pub created_at: String,
    pub messages: i64,
}

#[derive(Deserialize)]
struct People {
    users: Vec<Person>,
}

#[derive(Deserialize)]
struct Made {
    user: User,
}

/// Everyone on the server, oldest account first.
pub async fn people(client: &Client) -> ApiResult<Vec<Person>> {
    Ok(client.get::<People>("/admin/users").await?.users)
}

/// A new account on this server, signing in with `email` and `password`.
pub async fn create_account(client: &Client, email: &str, name: &str, password: &str) -> ApiResult<User> {
    let auth = derive_full(client, email, password).await?.auth;
    let body = json!({"username": email.trim(), "name": name.trim(), "auth": auth});
    Ok(client.post::<Made>("/admin/users", &body).await?.user)
}

/// A new password for someone who asked: their apps are signed out, and
/// their next sign-in makes a new identity (docs/ENCRYPTION.md).
pub async fn set_password(client: &Client, user_id: i64, email: &str, password: &str) -> ApiResult<()> {
    let auth = derive_full(client, email, password).await?.auth;
    let path = format!("/admin/users/{user_id}/password");
    client.act(Method::POST, &path, Some(&json!({"auth": auth}))).await
}

/// The server's numbers and every setting the console changes.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct State {
    pub version: String,
    pub address: String,
    pub server_id: String,
    /// `postgresql` or `sqlite`.
    pub database: String,
    /// Whether live events go between the server's processes through Redis.
    pub shared_events: bool,
    pub stats: Stats,
    pub registration_open: bool,
    pub worker_minutes: i64,
    pub max_upload_mb: i64,
    pub gifs: bool,
    pub mail: Mail,
    pub turnstile: Turnstile,
    pub homes: Homes,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub people: i64,
    pub channels: i64,
    pub messages: i64,
    /// Already worded, such as "12.4 MB".
    pub storage: String,
    pub sockets: i64,
}

/// The mail server, its password only as whether one is saved.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Mail {
    pub host: String,
    pub port: String,
    /// `starttls`, `tls` or `none`.
    pub security: String,
    pub username: String,
    pub from: String,
    pub has_password: bool,
    /// The address links in email open, the one the settings were saved from.
    pub links: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Turnstile {
    pub on: bool,
    /// `settings` when set in the console, `env` when by the environment.
    pub source: Option<String>,
    pub site_key: String,
}

/// Which homes' accounts may join (docs/IDENTITY.md).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Homes {
    /// `local`, `list` or `any`.
    pub policy: String,
    pub homes: Vec<String>,
    pub may_leave: bool,
    /// This server as a home, when it is one.
    pub domain: Option<String>,
}

pub async fn state(client: &Client) -> ApiResult<State> {
    client.get("/admin/state").await
}

/// Changes the settings in `body`, posted to the console's `path`.
pub async fn save(client: &Client, path: &str, body: &Value) -> ApiResult<()> {
    client.act(Method::POST, path, Some(body)).await
}

/// Someone from another home, by handle (`@ana@chat.example.org`), so they
/// can join while this server takes no new accounts.
pub async fn add_from_elsewhere(client: &Client, handle: &str, name: &str) -> ApiResult<User> {
    let body = json!({"handle": handle.trim(), "name": name.trim()});
    Ok(client.post::<Made>("/admin/users", &body).await?.user)
}

/// Deactivates someone (their apps are signed out) or brings them back.
pub async fn set_active(client: &Client, user_id: i64, active: bool) -> ApiResult<()> {
    save(client, &format!("/admin/users/{user_id}/active"), &json!({"active": active})).await
}

/// The owner hands the server to another admin, and stays an admin.
pub async fn transfer_owner(client: &Client, user_id: i64) -> ApiResult<()> {
    save(client, "/admin/owner", &json!({"user_id": user_id})).await
}

/// Sends a test message to your own address through the saved mail server.
pub async fn test_mail(client: &Client) -> ApiResult<()> {
    save(client, "/admin/mail/test", &json!({})).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_carries_the_profile_and_the_address() {
        let raw = r#"{"users": [{"id": 4, "display_name": "Cara", "is_admin": true, "role_ids": [2],
            "email": "cara@example.com", "created_at": "2026-12-03T10:00:00Z", "messages": 7}], "stats": {}}"#;
        let people: People = serde_json::from_str(raw).unwrap();
        let cara = &people.users[0];
        assert_eq!((cara.user.id, cara.user.display_name.as_str(), cara.user.is_admin), (4, "Cara", true));
        assert_eq!((cara.email.as_str(), cara.messages, cara.user.role_ids.clone()), ("cara@example.com", 7, vec![2]));
    }
}
