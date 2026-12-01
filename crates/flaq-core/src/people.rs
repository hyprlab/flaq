//! People, beyond their names (docs/API.md#people): what you show as,
//! friends, requests and blocks, and the notes you keep about someone,
//! sealed so only your apps read them (docs/ENCRYPTION.md#notes).

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::json;

use crate::api::{ApiResult, Client, Method};
use crate::identity::Identity;
use crate::models::User;

/// How someone stands toward you.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Friend,
    /// You asked them.
    Outgoing,
    /// They asked you.
    Incoming,
    Blocked,
}

impl Kind {
    pub fn parse(text: &str) -> Option<Kind> {
        serde_json::from_value(json!(text)).ok()
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Relationship {
    pub user_id: i64,
    #[serde(rename = "type")]
    pub kind: Kind,
}

#[derive(Deserialize)]
struct Me {
    user: User,
}

/// What others see you as: "online", "idle", "dnd" or "invisible".
pub async fn set_presence(client: &Client, presence: &str) -> ApiResult<User> {
    Ok(client.put::<Me>("/api/v1/me/presence", &json!({ "presence": presence })).await?.user)
}

pub async fn relationships(client: &Client) -> ApiResult<HashMap<i64, Kind>> {
    #[derive(Deserialize)]
    struct Listing {
        relationships: Vec<Relationship>,
    }
    let listing: Listing = client.get("/api/v1/relationships").await?;
    Ok(listing.relationships.into_iter().map(|r| (r.user_id, r.kind)).collect())
}

/// A friend request to the person with this username.
pub async fn befriend_handle(client: &Client, handle: &str) -> ApiResult<Relationship> {
    #[derive(Deserialize)]
    struct Reply {
        relationship: Relationship,
    }
    Ok(client.post::<Reply>("/api/v1/relationships", &json!({ "handle": handle })).await?.relationship)
}

/// Asks them to be friends (or accepts their request), or blocks them.
pub async fn relate(client: &Client, user_id: i64, kind: Kind) -> ApiResult<()> {
    let wanted = if kind == Kind::Blocked { "blocked" } else { "friend" };
    let body = json!({ "type": wanted });
    client.act(Method::PUT, &format!("/api/v1/relationships/{user_id}"), Some(&body)).await
}

/// Unfriends, cancels or turns down a request, or unblocks.
pub async fn unrelate(client: &Client, user_id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/relationships/{user_id}"), None).await
}

/// Your notes, opened; one that doesn't open is left out.
pub async fn notes(client: &Client, me: &Identity) -> ApiResult<HashMap<i64, String>> {
    #[derive(Deserialize)]
    struct Listing {
        notes: HashMap<String, String>,
    }
    let listing: Listing = client.get("/api/v1/notes").await?;
    Ok(listing
        .notes
        .into_iter()
        .filter_map(|(id, sealed)| {
            let id: i64 = id.parse().ok()?;
            Some((id, me.open_note(id, &sealed).ok()?))
        })
        .collect())
}

/// Keeps your note about someone, sealed; empty removes it.
pub async fn set_note(client: &Client, me: &Identity, about_id: i64, text: &str) -> ApiResult<()> {
    let sealed = if text.trim().is_empty() { String::new() } else { me.seal_note(about_id, text.trim()) };
    client.act(Method::PUT, &format!("/api/v1/notes/{about_id}"), Some(&json!({ "note": sealed }))).await
}

/// The friends you and someone share.
pub async fn mutual(client: &Client, user_id: i64) -> ApiResult<Vec<i64>> {
    #[derive(Deserialize)]
    struct Mutual {
        friend_ids: Vec<i64>,
    }
    Ok(client.get::<Mutual>(&format!("/api/v1/users/{user_id}/mutual")).await?.friend_ids)
}
