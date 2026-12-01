//! GIF search through the server, which asks KLIPY (docs/API.md#gifs): the
//! results, their pictures fetched from the server too, and a chosen GIF
//! made into a sealed upload, sent like any picture.

use serde::Deserialize;

use crate::api::{ApiResult, Client};
use crate::models::FileEntry;
use crate::uploads::upload;

/// One picture of a result: a path on the server, and its size.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct GifMedia {
    pub url: String,
    pub width: i64,
    pub height: i64,
    pub size: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Gif {
    pub id: String,
    pub title: String,
    /// Small, for the picker.
    pub preview: GifMedia,
    /// What is sent.
    pub gif: GifMedia,
}

#[derive(Deserialize)]
struct Found {
    gifs: Vec<Gif>,
    more: bool,
}

/// Results for `q`, or trending ones for nothing; and whether there are more.
pub async fn search(client: &Client, q: &str, page: i64) -> ApiResult<(Vec<Gif>, bool)> {
    let mut path = format!("/api/v1/gifs?page={page}");
    if !q.trim().is_empty() {
        path.push_str("&q=");
        path.push_str(&crate::api::urlencode(q.trim()));
    }
    let found: Found = client.get(&path).await?;
    Ok((found.gifs, found.more))
}

/// The GIF, fetched through the server and uploaded sealed, ready to send.
pub async fn upload_gif(client: &Client, gif: &Gif) -> ApiResult<FileEntry> {
    let bytes = client.bytes(&gif.gif.url).await?;
    let stem: String = gif.id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(60).collect();
    let name = format!("{}.gif", if stem.is_empty() { "gif" } else { &stem });
    upload(client, bytes, &name).await
}
