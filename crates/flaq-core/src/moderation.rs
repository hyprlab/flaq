//! Moderation and community (docs/API.md#moderation, #community, #automod,
//! #events, #invites): kicking, banning and timing out; the audit log; the
//! rules, screening, onboarding and welcome; AutoMod's rules, which this
//! app enforces on what is sent and read since the server can't read; the
//! server's scheduled events; and invite links.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{ApiResult, Client, Method};

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Community {
    pub rules: Vec<String>,
    pub screening: bool,
    pub verification_minutes: i64,
    pub welcome: Welcome,
    pub onboarding: Vec<Question>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Welcome {
    pub description: String,
    pub channel_ids: Vec<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Question {
    pub id: i64,
    pub title: String,
    pub options: Vec<Choice>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Choice {
    pub id: i64,
    pub label: String,
    pub role_ids: Vec<i64>,
}

/// An AutoMod rule: `kind` "keyword", "links" or "mentions".
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Rule {
    pub id: i64,
    pub name: String,
    pub kind: String,
    /// A keyword rule's words are hidden (automod::hide), with `salt`.
    pub words: Vec<String>,
    pub salt: String,
    pub limit: i64,
    pub exempt_role_ids: Vec<i64>,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AuditEntry {
    pub id: i64,
    pub user_id: Option<i64>,
    pub action: String,
    pub target_type: String,
    pub target_id: Option<i64>,
    pub details: Value,
    pub created_at: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Ban {
    pub user_id: i64,
    pub reason: String,
    pub at: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScheduledEvent {
    pub id: i64,
    pub title: String,
    pub description: String,
    pub starts_at: String,
    pub ends_at: Option<String>,
    pub channel_id: Option<i64>,
    pub location: String,
    pub created_by: Option<i64>,
    pub interested: i64,
    pub me_interested: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Invite {
    pub id: i64,
    pub code: String,
    pub link: String,
    pub created_by: Option<i64>,
    pub expires_at: Option<String>,
    pub max_uses: Option<i64>,
    pub uses: i64,
    pub channel_id: Option<i64>,
    pub vanity: bool,
}

// ———— moderation ————

pub async fn kick(client: &Client, user_id: i64, reason: &str) -> ApiResult<()> {
    let body = json!({ "reason": reason });
    client.act(Method::POST, &format!("/api/v1/users/{user_id}/kick"), Some(&body)).await
}

/// `delete_hours`: 0, 1, 24 or 168 hours of their messages deleted too.
pub async fn ban(client: &Client, user_id: i64, reason: &str, delete_hours: i64) -> ApiResult<()> {
    let body = json!({ "reason": reason, "delete_hours": delete_hours });
    client.act(Method::POST, &format!("/api/v1/users/{user_id}/ban"), Some(&body)).await
}

pub async fn unban(client: &Client, user_id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/bans/{user_id}"), None).await
}

pub async fn bans(client: &Client) -> ApiResult<Vec<Ban>> {
    #[derive(Deserialize)]
    struct Listing {
        bans: Vec<Ban>,
    }
    Ok(client.get::<Listing>("/api/v1/bans").await?.bans)
}

/// `minutes`: 1, 5, 10, 60, 1440 or 10080; None ends a timeout.
pub async fn timeout(client: &Client, user_id: i64, minutes: Option<i64>, reason: &str) -> ApiResult<()> {
    let body = json!({ "minutes": minutes, "reason": reason });
    client.act(Method::PUT, &format!("/api/v1/users/{user_id}/timeout"), Some(&body)).await
}

/// How many prune would remove, or with `dry_run` false, removes them.
pub async fn prune(client: &Client, days: i64, dry_run: bool) -> ApiResult<i64> {
    let got: Value = client.post("/api/v1/members/prune", &json!({ "days": days, "dry_run": dry_run })).await?;
    Ok(got["count"].as_i64().unwrap_or_default())
}

/// The newest entries, before `before` when given; and whether there are more.
pub async fn audit(client: &Client, before: Option<i64>) -> ApiResult<(Vec<AuditEntry>, bool)> {
    #[derive(Deserialize)]
    struct Page {
        entries: Vec<AuditEntry>,
        more: bool,
    }
    let path = before.map_or_else(|| "/api/v1/audit".to_owned(), |b| format!("/api/v1/audit?before={b}"));
    let page: Page = client.get(&path).await?;
    Ok((page.entries, page.more))
}

/// Someone's nickname here, yours or another's; empty clears it.
pub async fn set_nickname(client: &Client, user_id: i64, nickname: &str) -> ApiResult<()> {
    let body = json!({ "nickname": nickname });
    client.act(Method::PUT, &format!("/api/v1/users/{user_id}/nickname"), Some(&body)).await
}

// ———— community ————

pub async fn set_community(client: &Client, fields: &Value) -> ApiResult<Community> {
    client.put("/api/v1/community", fields).await
}

pub async fn accept_rules(client: &Client) -> ApiResult<()> {
    client.act(Method::POST, "/api/v1/me/rules", None).await
}

/// The answers chosen, as "question.option".
pub async fn onboard(client: &Client, option_ids: &[String]) -> ApiResult<()> {
    client.act(Method::POST, "/api/v1/me/onboarding", Some(&json!({ "option_ids": option_ids }))).await
}

// ———— AutoMod ————

pub use crate::automod::breaks;

pub async fn add_rule(client: &Client, rule: &Rule) -> ApiResult<()> {
    client.act(Method::POST, "/api/v1/automod", Some(&serde_json::to_value(rule).unwrap_or_default())).await
}

pub async fn change_rule(client: &Client, id: i64, fields: &Value) -> ApiResult<()> {
    client.act(Method::PATCH, &format!("/api/v1/automod/{id}"), Some(fields)).await
}

pub async fn remove_rule(client: &Client, id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/automod/{id}"), None).await
}

pub async fn rules(client: &Client) -> ApiResult<Vec<Rule>> {
    #[derive(Deserialize)]
    struct Listing {
        rules: Vec<Rule>,
    }
    Ok(client.get::<Listing>("/api/v1/automod").await?.rules)
}

// ———— events ————

pub async fn events(client: &Client) -> ApiResult<Vec<ScheduledEvent>> {
    #[derive(Deserialize)]
    struct Listing {
        events: Vec<ScheduledEvent>,
    }
    Ok(client.get::<Listing>("/api/v1/events").await?.events)
}

/// {title, description, starts_at, ends_at, channel_id, location}.
pub async fn make_event(client: &Client, fields: &Value) -> ApiResult<()> {
    client.act(Method::POST, "/api/v1/events", Some(fields)).await
}

pub async fn cancel_event(client: &Client, id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/events/{id}"), None).await
}

pub async fn interested(client: &Client, id: i64, yes: bool) -> ApiResult<()> {
    let method = if yes { Method::PUT } else { Method::DELETE };
    client.act(method, &format!("/api/v1/events/{id}/interested"), None).await
}

// ———— invites ————

pub async fn invites(client: &Client) -> ApiResult<Vec<Invite>> {
    #[derive(Deserialize)]
    struct Listing {
        invites: Vec<Invite>,
    }
    Ok(client.get::<Listing>("/api/v1/invites").await?.invites)
}

/// A link landing in `channel_id`, good for `days` (None: never).
/// A new invite link: `days` until it ends (None for never), and at most
/// `max_uses` joins (None for no limit).
pub async fn make_invite(
    client: &Client,
    channel_id: Option<i64>,
    days: Option<i64>,
    max_uses: Option<i64>,
) -> ApiResult<Invite> {
    #[derive(Deserialize)]
    struct Made {
        invite: Invite,
    }
    let body = json!({ "channel_id": channel_id, "days": days, "max_uses": max_uses });
    let made: Made = client.post("/api/v1/invites", &body).await?;
    Ok(made.invite)
}

pub async fn revoke_invite(client: &Client, id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/invites/{id}"), None).await
}

pub async fn set_vanity(client: &Client, code: &str) -> ApiResult<()> {
    client.act(Method::PUT, "/api/v1/invites/vanity", Some(&json!({ "code": code }))).await
}
