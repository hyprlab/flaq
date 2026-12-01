//! Animated pictures in messages (GIF and animated WebP), as Discord plays
//! them. A message carries only a still preview, so the first time one is
//! drawn the whole file is downloaded and opened (up to 10 MB) as a GPUI
//! asset, which redraws when it arrives; the still shows until then. Custom
//! emoji and the viewer open whole files already, so theirs play too.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use flaq_core::api::Client;
use flaq_core::models::FileEntry;
use flaq_core::uploads::download;
use gpui_kit::{App, Asset, Image, ImageSource, RenderImage};

use crate::io::io;

/// Larger ones stay still: the preview is enough.
const MOST: i64 = 10 << 20;

/// A sealed file to open, from the server its client reaches.
#[derive(Clone)]
pub struct Sealed {
    client: Client,
    entry: FileEntry,
}

impl Hash for Sealed {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.client.server(), self.entry.id).hash(state);
    }
}

pub enum Opened {}

impl Asset for Opened {
    type Source = Sealed;
    type Output = Option<Arc<RenderImage>>;

    fn load(source: Sealed, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let svg = cx.svg_renderer();
        async move {
            let Sealed { client, entry } = source;
            let bytes = io(async move { download(&client, &entry).await }).await.ok()?;
            let format = crate::pictures::format_of(&bytes);
            Image::from_bytes(format, bytes).to_image_data(svg).ok()
        }
    }
}

/// Whether a file may move: a GIF or WebP small enough to open whole.
pub fn moves(f: &FileEntry) -> bool {
    !crate::prefs::reduced_motion() && matches!(f.mime.as_str(), "image/gif" | "image/webp") && f.size <= MOST
}

/// The file, playing once opened; nothing until then.
pub fn source(client: &Client, f: &FileEntry) -> ImageSource {
    let sealed = Sealed { client: client.clone(), entry: f.clone() };
    ImageSource::Custom(Arc::new(move |window, cx| window.use_asset::<Opened>(&sealed, cx).flatten().map(Ok)))
}

#[cfg(test)]
mod tests {
    use flaq_core::models::FileEntry;

    #[test]
    fn what_moves() {
        let gif = FileEntry { mime: "image/gif".into(), size: 1000, ..FileEntry::default() };
        assert!(super::moves(&gif));
        assert!(!super::moves(&FileEntry { mime: "image/png".into(), ..gif.clone() }));
        assert!(!super::moves(&FileEntry { size: 20 << 20, ..gif }));
    }
}
