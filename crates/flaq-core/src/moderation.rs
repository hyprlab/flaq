//! Moderation and community (docs/API.md#moderation, #community, #automod,
//! #events, #invites): kicking, banning and timing out; the audit log; the
//! rules, screening, onboarding and welcome; AutoMod's rules, which this
//! app enforces on what is sent and read since the server can't read; the
//! server's scheduled events; and invite links.

use std::sync::LazyLock;

use regex::Regex;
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
    pub words: Vec<String>,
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

static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bhttps?://([a-z0-9.-]+)").expect("the link pattern compiles"));
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}_*'-]+").expect("the word pattern compiles"));

/// Whether `word` (with `*` standing for any letters at either end) is in `text`.
fn says(text: &str, word: &str) -> bool {
    let (starts, ends) = (word.starts_with('*'), word.ends_with('*'));
    let core = word.trim_matches('*');
    if core.is_empty() {
        return false;
    }
    if core.contains(' ') {
        return text.contains(core);
    }
    WORD.find_iter(text).any(|w| {
        let w = w.as_str();
        match (starts, ends) {
            (true, true) => w.contains(core),
            (true, false) => w.ends_with(core),
            (false, true) => w.starts_with(core),
            (false, false) => w == core,
        }
    })
}

/// The first enabled keyword or link rule `text` breaks, for someone holding
/// `roles`; mentions are the server's to count.
pub fn breaks<'a>(rules: &'a [Rule], text: &str, roles: &[i64]) -> Option<&'a Rule> {
    let lower = text.to_lowercase();
    rules.iter().filter(|r| r.enabled && !r.exempt_role_ids.iter().any(|id| roles.contains(id))).find(|r| {
        match r.kind.as_str() {
            "keyword" => r.words.iter().any(|w| says(&lower, w)),
            "links" => LINK.captures_iter(&lower).any(|c| {
                let host = c[1].trim_start_matches("www.");
                !r.words.iter().any(|d| host == d.as_str() || host.ends_with(&format!(".{d}")))
            }),
            _ => false,
        }
    })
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
pub async fn make_invite(client: &Client, channel_id: Option<i64>, days: Option<i64>) -> ApiResult<Invite> {
    #[derive(Deserialize)]
    struct Made {
        invite: Invite,
    }
    let made: Made = client.post("/api/v1/invites", &json!({ "channel_id": channel_id, "days": days })).await?;
    Ok(made.invite)
}

pub async fn revoke_invite(client: &Client, id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/invites/{id}"), None).await
}

pub async fn set_vanity(client: &Client, code: &str) -> ApiResult<()> {
    client.act(Method::PUT, "/api/v1/invites/vanity", Some(&json!({ "code": code }))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(kind: &str, words: &[&str]) -> Rule {
        Rule {
            kind: kind.into(),
            words: words.iter().map(|w| w.to_string()).collect(),
            enabled: true,
            ..Rule::default()
        }
    }

    #[test]
    fn keywords_match_whole_words_and_wildcards() {
        let rules = [rule("keyword", &["bad", "spam*", "*ware", "free money"])];
        assert!(breaks(&rules, "That is BAD.", &[]).is_some());
        assert!(breaks(&rules, "badge", &[]).is_none());
        assert!(breaks(&rules, "spammers", &[]).is_some());
        assert!(breaks(&rules, "malware here", &[]).is_some());
        assert!(breaks(&rules, "get free money now", &[]).is_some());
        assert!(breaks(&rules, "all fine", &[]).is_none());
    }

    #[test]
    fn links_only_from_allowed_domains_and_exempt_roles() {
        let mut rules = [rule("links", &["example.com"])];
        assert!(breaks(&rules, "see https://docs.example.com/a", &[]).is_none());
        assert!(breaks(&rules, "see http://evil.test/a", &[]).is_some());
        rules[0].exempt_role_ids = vec![7];
        assert!(breaks(&rules, "see http://evil.test/a", &[7]).is_none());
        rules[0].enabled = false;
        assert!(breaks(&rules, "see http://evil.test/a", &[]).is_none());
    }
}
