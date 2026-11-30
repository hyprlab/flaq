//! How the sidebar lays out a server's channels (docs/API.md#conversations):
//! its categories, and each channel's place in or outside them. Admins
//! change it; everyone hears `layout.changed` and fetches it again.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::api::{ApiResult, Client, Method};
use crate::models::Category;

/// Where one channel sits.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Place {
    pub id: i64,
    pub category_id: Option<i64>,
    pub position: i64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Layout {
    pub categories: Vec<Category>,
    pub channels: Vec<Place>,
}

pub async fn fetch(client: &Client) -> ApiResult<Layout> {
    client.get("/api/v1/layout").await
}

pub async fn add_category(client: &Client, name: &str) -> ApiResult<()> {
    client.act(Method::POST, "/api/v1/categories", Some(&json!({"name": name}))).await
}

pub async fn rename_category(client: &Client, id: i64, name: &str) -> ApiResult<()> {
    client.act(Method::PATCH, &format!("/api/v1/categories/{id}"), Some(&json!({"name": name}))).await
}

pub async fn remove_category(client: &Client, id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/categories/{id}"), None).await
}

/// The whole order: categories as listed, each with its channels in order,
/// and the channels outside any.
pub async fn arrange(client: &Client, categories: &[(i64, Vec<i64>)], loose: &[i64]) -> ApiResult<()> {
    let groups: Vec<_> = categories.iter().map(|(id, ids)| json!({"id": id, "channel_ids": ids})).collect();
    let body = json!({"categories": groups, "uncategorized": loose});
    client.act(Method::PUT, "/api/v1/layout", Some(&body)).await
}
