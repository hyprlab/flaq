//! A file on its way into a message and back out (docs/API.md#files): its
//! type from its name, its kind for the server, an image's size and a small
//! preview, sealed under a fresh key and uploaded; and downloaded and opened
//! with the key its message carries.

use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use image::ImageReader;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use serde::Deserialize;

use crate::api::{ApiError, ApiResult, Client};
use crate::codec::{b64d, b64e, random};
use crate::file::{open_file, seal_file};
use crate::models::FileEntry;

/// The longest side a preview starts at, and the size it must fit under,
/// as the web client made them.
const SIDES: [u32; 3] = [400, 300, 200];
const BUDGET: usize = 40 * 1024;

const TYPES: &[(&str, &str)] = &[
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("png", "image/png"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("svg", "image/svg+xml"),
    ("heic", "image/heic"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
    ("mov", "video/quicktime"),
    ("mkv", "video/x-matroska"),
    ("mp3", "audio/mpeg"),
    ("ogg", "audio/ogg"),
    ("opus", "audio/opus"),
    ("wav", "audio/wav"),
    ("m4a", "audio/mp4"),
    ("flac", "audio/flac"),
    ("pdf", "application/pdf"),
    ("zip", "application/zip"),
    ("txt", "text/plain"),
    ("md", "text/markdown"),
    ("csv", "text/csv"),
    ("json", "application/json"),
];

/// A file's type, from the end of its name.
pub fn mime_of(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    TYPES.iter().find(|(e, _)| *e == ext).map_or("application/octet-stream", |(_, m)| m)
}

/// What the server is told a file is: image, video, audio or file.
pub fn kind_of(mime: &str) -> &'static str {
    match mime.split('/').next() {
        Some("image") => "image",
        Some("video") => "video",
        Some("audio") => "audio",
        _ => "file",
    }
}

/// (width, height, preview) of an image this app can read; otherwise none.
/// A picture's size and its small preview, as a file entry carries them.
pub fn image_facts(data: &[u8]) -> (Option<i64>, Option<i64>, Option<String>) {
    let Ok(img) = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|_| ())
        .and_then(|r| r.decode().map_err(|_| ()))
    else {
        return (None, None, None);
    };
    let (w, h) = (img.width(), img.height());
    let thumb = SIDES.iter().find_map(|side| {
        let small = if w.max(h) > *side { img.resize(*side, *side, FilterType::Triangle) } else { img.clone() };
        [80u8, 60, 45].iter().find_map(|q| {
            let mut out = Vec::new();
            JpegEncoder::new_with_quality(&mut out, *q).encode_image(&small.to_rgb8()).ok()?;
            (out.len() <= BUDGET).then(|| format!("data:image/jpeg;base64,{}", STANDARD.encode(&out)))
        })
    });
    (Some(i64::from(w)), Some(i64::from(h)), thumb)
}

#[derive(Deserialize)]
struct Made {
    file: MadeFile,
}

#[derive(Deserialize)]
struct MadeFile {
    id: i64,
}

/// What the app worked out about a sound or video before sending it: a
/// video's poster and size, and the length, and a sound's waveform.
#[derive(Clone, Debug, Default)]
pub struct MediaFacts {
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub thumb: Option<String>,
    pub duration: Option<f64>,
    pub waveform: Option<String>,
}

/// Seals and uploads a file; the entry goes into the message that sends it.
pub async fn upload(client: &Client, data: Vec<u8>, name: &str) -> ApiResult<FileEntry> {
    upload_with(client, data, name, MediaFacts::default()).await
}

/// The same, with what the app knows of a sound or video.
pub async fn upload_with(client: &Client, data: Vec<u8>, name: &str, facts: MediaFacts) -> ApiResult<FileEntry> {
    let mime = mime_of(name);
    let (key, size) = (random::<32>(), data.len() as i64);
    let (width, height, thumb, sealed) = tokio::task::spawn_blocking(move || {
        let (w, h, t) =
            if kind_of(mime) == "image" && mime != "image/svg+xml" { image_facts(&data) } else { (None, None, None) };
        (w, h, t, seal_file(&data, &key))
    })
    .await
    .map_err(|e| ApiError::new(e.to_string()))?;
    let part = reqwest::multipart::Part::bytes(sealed).file_name("sealed");
    let form = reqwest::multipart::Form::new().part("file", part).text("kind", kind_of(mime));
    let made: Made = client.upload("/api/v1/files", form).await?;
    Ok(FileEntry {
        id: made.file.id,
        key: b64e(&key),
        name: name.to_owned(),
        mime: mime.to_owned(),
        size,
        width: width.or(facts.width),
        height: height.or(facts.height),
        thumb: thumb.or(facts.thumb),
        duration: facts.duration,
        waveform: facts.waveform,
        ..FileEntry::default()
    })
}

/// The file a message carries, downloaded and opened.
pub async fn download(client: &Client, entry: &FileEntry) -> ApiResult<Vec<u8>> {
    let blob = client.bytes(&format!("/files/{}", entry.id)).await?;
    let key: [u8; 32] =
        b64d(&entry.key)?.try_into().map_err(|_| ApiError::new(tr!("That file's key could not be read.")))?;
    tokio::task::spawn_blocking(move || open_file(&blob, &key))
        .await
        .map_err(|e| ApiError::new(e.to_string()))?
        .map_err(Into::into)
}

/// A preview's bytes and whether they are WebP (else JPEG or PNG), from its `data:` URL.
/// A spoiler picture's stand-in: its preview, blurred past knowing, as JPEG.
pub fn veiled(thumb: &str) -> Option<Vec<u8>> {
    let (bytes, _) = thumb_bytes(thumb)?;
    let img = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.decode().ok()?;
    let blurred = img.resize(48, 48, FilterType::Triangle).blur(5.).resize(160, 160, FilterType::CatmullRom);
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 70).encode_image(&blurred.to_rgb8()).ok()?;
    Some(out)
}

pub fn thumb_bytes(thumb: &str) -> Option<(Vec<u8>, &str)> {
    let (head, data) = thumb.strip_prefix("data:")?.split_once(";base64,")?;
    Some((STANDARD.decode(data).ok()?, head))
}

/// Sets your picture on this server from an image file's bytes, or removes
/// it with None. Unlike a message's files it isn't sealed: the server makes
/// a square WebP of it and shows it to everyone there, like your name.
pub async fn set_avatar(client: &Client, image: Option<Vec<u8>>) -> ApiResult<crate::models::User> {
    set_picture(client, "avatar", image).await
}

/// The wide picture atop your profile, likewise: the server crops it.
pub async fn set_banner(client: &Client, image: Option<Vec<u8>>) -> ApiResult<crate::models::User> {
    set_picture(client, "banner", image).await
}

async fn set_picture(client: &Client, which: &str, image: Option<Vec<u8>>) -> ApiResult<crate::models::User> {
    #[derive(serde::Deserialize)]
    struct Reply {
        user: crate::models::User,
    }
    let path = format!("/api/v1/me/{which}");
    let reply: Reply = match image {
        Some(data) => {
            let part = reqwest::multipart::Part::bytes(data).file_name(which.to_owned());
            client.upload(&path, reqwest::multipart::Form::new().part("file", part)).await?
        }
        None => client.call(crate::api::Method::DELETE, &path, None).await?,
    };
    Ok(reply.user)
}

/// Every custom emoji on this server, by name.
pub async fn custom_emoji(client: &Client) -> ApiResult<Vec<crate::models::CustomEmoji>> {
    #[derive(serde::Deserialize)]
    struct Listing {
        emoji: Vec<crate::models::CustomEmoji>,
    }
    Ok(client.get::<Listing>("/api/v1/emoji").await?.emoji)
}

/// Adds a named picture, a custom emoji or a sticker, from an image file's
/// bytes; the server scales it.
pub(crate) async fn add_named(client: &Client, path: &str, name: &str, image: Vec<u8>) -> ApiResult<()> {
    let part = reqwest::multipart::Part::bytes(image).file_name("image");
    let form = reqwest::multipart::Form::new().text("name", name.to_owned()).part("image", part);
    client.upload::<serde_json::Value>(path, form).await.map(|_| ())
}

pub async fn add_emoji(client: &Client, name: &str, image: Vec<u8>) -> ApiResult<()> {
    add_named(client, "/api/v1/emoji", name, image).await
}

pub async fn remove_emoji(client: &Client, name: &str) -> ApiResult<()> {
    client.act(crate::api::Method::DELETE, &format!("/api/v1/emoji/{name}"), None).await
}

#[derive(serde::Deserialize)]
struct ServerReply {
    server: crate::models::ServerInfo,
}

/// Renames the server (an admin's): everyone sees it in the rail.
pub async fn rename_server(client: &Client, name: &str) -> ApiResult<crate::models::ServerInfo> {
    let body = serde_json::json!({"name": name});
    Ok(client.call::<ServerReply>(crate::api::Method::POST, "/admin/server/name", Some(&body)).await?.server)
}

/// Sets the server's icon from an image file's bytes, or removes it.
pub async fn set_server_icon(client: &Client, image: Option<Vec<u8>>) -> ApiResult<crate::models::ServerInfo> {
    let reply: ServerReply = match image {
        Some(data) => {
            let part = reqwest::multipart::Part::bytes(data).file_name("icon");
            client.upload("/admin/server/icon", reqwest::multipart::Form::new().part("file", part)).await?
        }
        None => client.call(crate::api::Method::DELETE, "/admin/server/icon", None).await?,
    };
    Ok(reply.server)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_and_kinds_from_names() {
        assert_eq!(mime_of("Photo.JPG"), "image/jpeg");
        assert_eq!(kind_of(mime_of("song.flac")), "audio");
        assert_eq!(mime_of("README"), "application/octet-stream");
        assert_eq!(kind_of("application/pdf"), "file");
    }

    #[test]
    fn an_image_gets_its_size_and_a_preview_within_budget() {
        let img = image::RgbImage::from_fn(1600, 900, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let (w, h, thumb) = image_facts(&png);
        assert_eq!((w, h), (Some(1600), Some(900)));
        let thumb = thumb.unwrap();
        let (bytes, mime) = thumb_bytes(&thumb).unwrap();
        assert!(bytes.len() <= BUDGET && mime == "image/jpeg");
        assert_eq!(image_facts(b"not an image"), (None, None, None));
    }
}
