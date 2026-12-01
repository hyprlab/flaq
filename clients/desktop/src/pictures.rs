//! Pictures a server keeps behind its sign-in: people's avatars, and later
//! custom emoji. Each is fetched once by the workspace of its server and kept
//! for every view to draw, by its full address (the server's and the path),
//! so two servers' `/api/v1/users/3/avatar` never mix.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::{App, Context, Global, Image, ImageFormat};

use flaq_core::api::Client;

use crate::io::io;
use crate::workspace::Workspace;

#[derive(Default)]
pub struct Pictures {
    ready: HashMap<String, Arc<Image>>,
    asked: HashSet<String>,
}

impl Global for Pictures {}

/// The picture at `url` (a full address), once it has arrived.
pub fn picture(url: &str, cx: &App) -> Option<Arc<Image>> {
    cx.try_global::<Pictures>()?.ready.get(url).cloned()
}

/// The image format of `bytes`, by their first few.
pub fn format_of(bytes: &[u8]) -> ImageFormat {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => ImageFormat::Png,
        [b'G', b'I', b'F', ..] => ImageFormat::Gif,
        [0xFF, 0xD8, ..] => ImageFormat::Jpeg,
        _ => ImageFormat::Webp,
    }
}

/// The picture at `url`, a full address on the server `client` reaches,
/// fetched for any view unless it is here or on its way; the view is drawn
/// again when it arrives.
pub fn fetch<T: 'static>(client: &Client, url: &str, cx: &mut Context<T>) {
    let Some(path) = url.strip_prefix(client.server()).map(str::to_owned) else { return };
    let pictures = cx.default_global::<Pictures>();
    if pictures.ready.contains_key(url) || !pictures.asked.insert(url.to_owned()) {
        return;
    }
    let (client, url) = (client.clone(), url.to_owned());
    cx.spawn(async move |this, cx| {
        let Ok(bytes) = io(async move { client.bytes(&path).await }).await else { return };
        let image = Arc::new(Image::from_bytes(format_of(&bytes), bytes));
        cx.update(|cx| {
            cx.default_global::<Pictures>().ready.insert(url, image);
        });
        let _ = this.update(cx, |_, cx| cx.notify());
    })
    .detach();
}

impl Workspace {
    /// A path on this server as the full address pictures are kept by.
    pub fn full_address(&self, path: &str) -> String {
        format!("{}{}", self.client.server(), path)
    }

    /// Fetches the picture at `url` (a full address on this server) unless
    /// it is here or on its way; the window is drawn again when it arrives.
    pub fn fetch_picture(&self, url: &str, cx: &mut Context<Self>) {
        fetch(&self.client, url, cx);
    }

    /// A person as this app keeps them: their avatar's full address, fetched.
    pub fn take_user(&mut self, mut u: flaq_core::models::User, cx: &mut Context<Self>) -> flaq_core::models::User {
        if let Some(path) = u.avatar_url.take() {
            let url = if path.starts_with('/') { self.full_address(&path) } else { path };
            self.fetch_picture(&url, cx);
            u.avatar_url = Some(url);
        }
        // Fetched when a profile shows it.
        u.banner_url =
            u.banner_url.take().map(|path| if path.starts_with('/') { self.full_address(&path) } else { path });
        u
    }
}
