//! Stickers (docs/API.md#stickers): the server's own pictures, sent on their
//! own. Which one a message sends is sealed in it; the list and the
//! pictures are the server's, like custom emoji.

use serde::{Deserialize, Serialize};

use crate::api::{ApiResult, Client, Method};
use crate::models::Sticker;

/// The sticker a message sends, as its sealed payload carries it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StickerRef {
    pub id: i64,
    pub name: String,
}

pub async fn list(client: &Client) -> ApiResult<Vec<Sticker>> {
    #[derive(Deserialize)]
    struct Listing {
        stickers: Vec<Sticker>,
    }
    Ok(client.get::<Listing>("/api/v1/stickers").await?.stickers)
}

/// Adds a sticker from an image file's bytes; the server scales it.
pub async fn add(client: &Client, name: &str, image: Vec<u8>) -> ApiResult<()> {
    crate::uploads::add_named(client, "/api/v1/stickers", name, image).await
}

pub async fn remove(client: &Client, id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/stickers/{id}"), None).await
}
