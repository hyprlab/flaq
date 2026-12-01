//! Link previews, made by the sender's app as Discord's server makes them:
//! each link's page is fetched here, its title, description, site name,
//! color and picture taken, and the picture uploaded sealed like a file. The
//! preview goes in the sealed message, so readers' apps draw it without ever
//! reaching the site (docs/ENCRYPTION.md#messages).

use std::net::IpAddr;
use std::sync::LazyLock;
use std::time::Duration;

use fancy_regex::Regex;
use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::api::Client;
use crate::markup::{Atom, Block, Line};
use crate::models::FileEntry;

/// One link's preview.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Embed {
    pub url: String,
    pub site: String,
    pub title: String,
    pub description: String,
    /// The page's theme color, `#rrggbb` (a bot's or webhook's may be 0xRRGGBB).
    #[serde(deserialize_with = "color")]
    pub color: Option<String>,
    pub image: Option<FileEntry>,
    /// The link is the picture itself: drawn as the picture alone.
    pub bare: bool,
    /// A bot's or webhook's: name and value pairs, and a line under it all.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<EmbedField>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub footer: String,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct EmbedField {
    pub name: String,
    pub value: String,
    pub inline: bool,
}

/// `#rrggbb`, from that or from a number as Discord's embeds give it.
fn color<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let raw: Option<serde_json::Value> = serde::Deserialize::deserialize(d)?;
    Ok(match raw {
        Some(serde_json::Value::String(s)) => Some(s),
        Some(serde_json::Value::Number(n)) => n.as_u64().map(|n| format!("#{n:06x}")),
        _ => None,
    })
}

/// At most this many links in a message are previewed, as in Discord.
const MOST: usize = 5;
const PAGE_BYTES: usize = 1 << 20;
const PICTURE_BYTES: usize = 8 << 20;
const AGENT: &str = "Mozilla/5.0 (compatible; Flaq link preview; +https://flaq.dev)";

static META: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<meta\s[^>]*>").expect("meta"));
static ATTR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)([a-z][a-z0-9:_-]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#).expect("attr"));
static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").expect("title"));

/// The links a message's text would preview: not inside code or a spoiler,
/// nor written `<https://...>`, which Discord takes as "no preview".
pub fn links(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut take = |line: &Line| {
        for span in line.iter().filter(|s| !s.style.spoiler) {
            if let Atom::Link(url) = &span.atom
                && !text.contains(&format!("<{url}>"))
                && !out.contains(url)
            {
                out.push(url.clone());
            }
        }
    };
    for block in crate::markdown::parse(text) {
        match &block {
            Block::Line(l) | Block::Heading(_, l) | Block::Subtext(l) | Block::Item { line: l, .. } => take(l),
            Block::Quote(lines) => lines.iter().for_each(&mut take),
            Block::Pre(_) | Block::Code { .. } => {}
        }
    }
    out.truncate(MOST);
    out
}

/// A host on this computer or its network, which is never fetched: a
/// preview would show others what only the sender can reach.
fn private(url: &Url) -> bool {
    let Some(host) = url.host_str() else { return true };
    let host = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    if let Ok(ip) = host.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_unspecified(),
            IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified() || (v6.segments()[0] & 0xfe00) == 0xfc00,
        };
    }
    !host.contains('.') || [".local", ".lan", ".internal", ".home.arpa", ".localhost"].iter().any(|s| host.ends_with(s))
}

fn web() -> Option<reqwest::Client> {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 || private(attempt.url()) { attempt.stop() } else { attempt.follow() }
    });
    reqwest::Client::builder().user_agent(AGENT).timeout(Duration::from_secs(6)).redirect(policy).build().ok()
}

/// A response's body, up to `most` bytes; None past it.
async fn body(mut resp: reqwest::Response, most: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        out.extend_from_slice(&chunk);
        if out.len() > most {
            return None;
        }
    }
    Some(out)
}

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            n if n.starts_with("#x") || n.starts_with("#X") => {
                u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32)
            }
            n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let cut: String = text.chars().take(most - 1).collect();
    format!("{}…", cut.trim_end())
}

/// What a page's head says of it: its meta tags by property or name, and
/// its title.
pub(crate) fn read_page(html: &str) -> Vec<(String, String)> {
    let head = html.find("</head>").map_or(html, |end| &html[..end]);
    let mut out = Vec::new();
    for tag in META.find_iter(head).flatten() {
        let (mut key, mut content) = (None, None);
        for caps in ATTR.captures_iter(tag.as_str()).flatten() {
            let value = caps.get(2).or(caps.get(3)).or(caps.get(4)).map_or("", |m| m.as_str());
            match caps[1].to_ascii_lowercase().as_str() {
                "property" | "name" => key = Some(value.to_ascii_lowercase()),
                "content" => content = Some(decode(value)),
                _ => {}
            }
        }
        if let (Some(k), Some(c)) = (key, content) {
            out.push((k, c));
        }
    }
    if let Ok(Some(caps)) = TITLE.captures(head) {
        out.push(("<title>".into(), decode(&caps[1])));
    }
    out
}

fn first<'a>(meta: &'a [(String, String)], keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| meta.iter().find(|(key, v)| key == k && !v.is_empty()).map(|(_, v)| v.as_str()))
}

fn picture_name(mime: &str) -> Option<&'static str> {
    match mime {
        "image/png" => Some("preview.png"),
        "image/jpeg" => Some("preview.jpg"),
        "image/gif" => Some("preview.gif"),
        "image/webp" => Some("preview.webp"),
        _ => None,
    }
}

fn mime(resp: &reqwest::Response) -> String {
    let raw = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    raw.split(';').next().unwrap_or_default().trim().to_ascii_lowercase()
}

/// A picture at `url`, uploaded sealed.
async fn picture(client: &Client, web: &reqwest::Client, url: &Url) -> Option<FileEntry> {
    if private(url) {
        return None;
    }
    let resp = web.get(url.clone()).send().await.ok()?.error_for_status().ok()?;
    let name = picture_name(&mime(&resp))?;
    let data = body(resp, PICTURE_BYTES).await?;
    crate::uploads::upload(client, data, name).await.ok()
}

async fn one(client: &Client, web: &reqwest::Client, link: String) -> Option<Embed> {
    let url = Url::parse(&link).ok()?;
    if private(&url) {
        return None;
    }
    let resp = web.get(url.clone()).send().await.ok()?.error_for_status().ok()?;
    let kind = mime(&resp);
    if picture_name(&kind).is_some() {
        let image = picture(client, web, &url).await;
        return image.map(|image| Embed { url: link, image: Some(image), bare: true, ..Embed::default() });
    }
    if kind != "text/html" && kind != "application/xhtml+xml" {
        return None;
    }
    let page = body(resp, PAGE_BYTES).await.unwrap_or_default();
    let meta = read_page(&String::from_utf8_lossy(&page));
    let title = first(&meta, &["og:title", "twitter:title", "<title>"]).unwrap_or_default();
    let description = first(&meta, &["og:description", "twitter:description", "description"]).unwrap_or_default();
    if title.is_empty() && description.is_empty() {
        return None;
    }
    let site =
        first(&meta, &["og:site_name"]).map_or_else(|| url.host_str().unwrap_or_default().to_owned(), str::to_owned);
    let color = first(&meta, &["theme-color"])
        .filter(|c| c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|h| h.is_ascii_hexdigit()))
        .map(str::to_owned);
    let shown =
        first(&meta, &["og:image", "og:image:url", "og:image:secure_url", "twitter:image", "twitter:image:src"]);
    let image = match shown.and_then(|s| url.join(s).ok()) {
        Some(src) => picture(client, web, &src).await,
        None => None,
    };
    Some(Embed {
        url: link,
        site: clip(&site, 80),
        title: clip(title, 200),
        description: clip(description, 350),
        color,
        image,
        ..Embed::default()
    })
}

/// Previews of the links in `text`, those that could be made, in order.
pub async fn make(client: &Client, text: &str) -> Vec<Embed> {
    let wanted = links(text);
    let Some(web) = (!wanted.is_empty()).then(web).flatten() else { return Vec::new() };
    let all = futures_util::future::join_all(wanted.into_iter().map(|l| one(client, &web, l))).await;
    all.into_iter().flatten().collect()
}

/// An edit's previews: those of links still in the text kept, and with
/// `fetch`, the new ones made.
pub async fn remake(client: &Client, text: &str, before: &[Embed], fetch: bool) -> Vec<Embed> {
    let wanted = links(text);
    let web = if fetch { web() } else { None };
    let made = wanted.into_iter().map(|link| {
        let kept = before.iter().find(|e| e.url == link).cloned();
        let web = web.as_ref();
        async move {
            match (kept, web) {
                (Some(e), _) => Some(e),
                (None, Some(web)) => one(client, web, link).await,
                (None, None) => None,
            }
        }
    });
    futures_util::future::join_all(made).await.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_links_are_previewed() {
        let text = "see https://a.example/x and <https://b.example> `https://c.example` ||https://d.example|| \
                    > https://e.example\n```\nhttps://f.example\n```";
        assert_eq!(links(text), vec!["https://a.example/x", "https://e.example"]);
    }

    #[test]
    fn private_addresses_are_never_fetched() {
        for url in [
            "http://localhost:8000",
            "http://10.0.1.4/",
            "http://192.168.1.1",
            "http://[::1]/",
            "http://nas.local",
            "http://router",
        ] {
            assert!(private(&Url::parse(url).unwrap()), "{url}");
        }
        assert!(!private(&Url::parse("https://example.com/a").unwrap()));
        assert!(!private(&Url::parse("http://93.184.216.34/").unwrap()));
    }

    #[test]
    fn a_pages_head_is_read() {
        let html = r#"<html><head><title>Plain &amp; simple</title>
            <meta property="og:title" content="The &quot;real&quot; title">
            <meta content='A page about &#x41;da' name="description">
            <meta name=theme-color content=#5F35F3>
            </head><body><meta property="og:title" content="not this"></body>"#;
        let meta = read_page(html);
        assert_eq!(first(&meta, &["og:title", "<title>"]), Some("The \"real\" title"));
        assert_eq!(first(&meta, &["description"]), Some("A page about Ada"));
        assert_eq!(first(&meta, &["theme-color"]), Some("#5F35F3"));
        assert_eq!(first(&meta, &["<title>"]), Some("Plain & simple"));
    }
}
