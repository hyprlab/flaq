//! Who is in a conversation (docs/API.md#conversations): listing them,
//! adding people to a channel, and removing someone, which the owner or an
//! admin may do.

use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

use crate::api::{ApiResult, Client};
use crate::models::User;

/// A member, and their part in the conversation: owner or member.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Member {
    #[serde(flatten)]
    pub user: User,
    pub role: String,
}

pub async fn members(client: &Client, conv_id: i64) -> ApiResult<Vec<Member>> {
    #[derive(Deserialize)]
    struct Members {
        members: Vec<Member>,
    }
    Ok(client.get::<Members>(&format!("/api/v1/conversations/{conv_id}/members")).await?.members)
}

pub async fn add(client: &Client, conv_id: i64, user_ids: &[i64]) -> ApiResult<()> {
    let body = json!({"user_ids": user_ids});
    client.act(Method::POST, &format!("/api/v1/conversations/{conv_id}/members"), Some(&body)).await
}

pub async fn remove(client: &Client, conv_id: i64, user_id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/conversations/{conv_id}/members/{user_id}"), None).await
}
