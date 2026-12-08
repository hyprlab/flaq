//! What flaq.dev publishes about each release, read (updates.rs): the zsync
//! file naming the newest AppImage, and the update feed (Sparkle's appcast
//! format) with the Windows installers, flaq.dev's signature on each, and
//! every release's notes.

use crate::updates::{Check, File, Found, Note};

/// The newest AppImage a zsync file names: its version, from the file's
/// name (Flaq-<version>-x86_64.AppImage, or aarch64 on ARM: only this
/// machine's), and where it is, its size and its SHA-1, from the lines
/// before the checksums.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn from_zsync(data: &[u8]) -> Option<Found> {
    let end = data.windows(2).position(|w| w == b"\n\n")?;
    let head = String::from_utf8_lossy(&data[..end]);
    let (mut name, mut url, mut sha1, mut length) = (None, None, None, None);
    for line in head.lines() {
        let Some((key, value)) = line.split_once(": ") else { continue };
        let value = value.trim();
        match key {
            "Filename" => name = Some(value),
            "URL" => url = Some(value),
            "SHA-1" => sha1 = Some(value.to_ascii_lowercase()),
            "Length" => length = value.parse().ok(),
            _ => {}
        }
    }
    let suffix = format!("-{}.AppImage", std::env::consts::ARCH);
    let version = name?.strip_prefix("Flaq-")?.strip_suffix(suffix.as_str())?;
    semver::Version::parse(version).ok()?;
    let (url, sha1, length) = (url?.to_owned(), sha1?, length?);
    let hex = sha1.len() == 40 && sha1.bytes().all(|b| b.is_ascii_hexdigit());
    (url.starts_with("https://") && hex).then(|| Found {
        version: version.to_owned(),
        file: Some(File { url, length, check: Check::Sha1(sha1) }),
        notes: Vec::new(),
    })
}

/// What the feed calls this machine's processor (sparkle:os).
fn appcast_os() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "windows-arm64",
        "x86" => "windows-x86",
        _ => "windows-x64",
    }
}

/// The newest release the feed offers this machine, with its installer
/// where the item has one the app can check (over HTTPS, and signed). An
/// item for another processor is left out.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn from_appcast(xml: &str) -> Option<Found> {
    let mine = format!("{}\"", appcast_os());
    xml.split("<item>")
        .skip(1)
        .filter(|item| item.split_once("sparkle:os=\"").is_none_or(|(_, os)| os.starts_with(&mine)))
        .filter_map(|item| Some((semver::Version::parse(version_of(item)?).ok()?, item)))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(version, item)| Found { version: version.to_string(), file: installer(item), notes: item_notes(item) })
}

/// The notes of `version` in the feed, from whichever item has them.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn notes_in(xml: &str, version: &str) -> Vec<Note> {
    xml.split("<item>").skip(1).find(|item| version_of(item) == Some(version)).map(item_notes).unwrap_or_default()
}

fn version_of(item: &str) -> Option<&str> {
    between(item, "<sparkle:version>", "</sparkle:version>").map(str::trim)
}

fn installer(item: &str) -> Option<File> {
    let url = unescape(attr(item, "url")?);
    let length = attr(item, "length")?.parse().ok()?;
    let signature = attr(item, "sparkle:edSignature")?.to_owned();
    url.starts_with("https://").then_some(File { url, length, check: Check::Signed(signature) })
}

fn item_notes(item: &str) -> Vec<Note> {
    between(item, "<description>", "</description>").map(|html| notes(&unescape(html))).unwrap_or_default()
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    text.split_once(open)?.1.split_once(close).map(|(inside, _)| inside)
}

/// An attribute's value, as `name="value"`.
fn attr<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    between(text, &format!(" {name}=\""), "\"")
}

/// A release's notes from their HTML: its headings and list items, as text.
fn notes(html: &str) -> Vec<Note> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some((_, after)) = rest.split_once('<') {
        let Some((tag, body)) = after.split_once('>') else { break };
        let name = tag.split_whitespace().next().unwrap_or_default();
        let heading = matches!(name, "h1" | "h2" | "h3" | "h4");
        if !heading && name != "li" {
            rest = body;
            continue;
        }
        let (inside, next) = body.split_once(format!("</{name}>").as_str()).unwrap_or((body, ""));
        let text = unescape(&strip_tags(inside)).split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            out.push(if heading { Note::Heading(text.trim_end_matches(':').to_owned()) } else { Note::Item(text) });
        }
        rest = next;
    }
    out
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

/// Text with its character references (`&amp;`, `&#x27;`) written out.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let named = after.split_once(';').filter(|(name, _)| name.len() <= 8);
        match named.and_then(|(name, tail)| Some((character(name)?, tail))) {
            Some((c, tail)) => {
                out.push(c);
                rest = tail;
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn character(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zsync_file_names_the_appimage() {
        let zsync = |arch: &str| {
            let name = format!("Flaq-1.0.0-beta.10-{arch}.AppImage");
            let head = format!(
                "zsync: 0.6.2\nFilename: {name}\nBlocksize: 2048\nLength: 42310136\nURL: https://flaq.dev/appimage/9/{name}\nSHA-1: 4DA72E20F94DF8BDD92116AF4F814F5B5D4813DD\n\n"
            );
            [head.as_bytes(), b"\x00\x9f binary"].concat()
        };
        let arch = std::env::consts::ARCH;
        let found = from_zsync(&zsync(arch)).expect("a zsync file");
        assert_eq!(found.version, "1.0.0-beta.10");
        let file = found.file.expect("its file");
        assert_eq!(file.url, format!("https://flaq.dev/appimage/9/Flaq-1.0.0-beta.10-{arch}.AppImage"));
        assert_eq!(file.length, 42310136);
        assert_eq!(file.check, Check::Sha1("4da72e20f94df8bdd92116af4f814f5b5d4813dd".into()));
        // Another processor's AppImage is never this machine's update.
        let other = if arch == "aarch64" { "x86_64" } else { "aarch64" };
        assert!(from_zsync(&zsync(other)).is_none());
    }

    #[test]
    fn a_zsync_file_over_plain_http_is_refused() {
        let data = b"Filename: Flaq-1.0.0-x86_64.AppImage\nLength: 1\nURL: http://flaq.dev/a\nSHA-1: 4da72e20f94df8bdd92116af4f814f5b5d4813dd\n\n";
        assert_eq!(from_zsync(data), None);
    }

    #[test]
    fn the_newest_in_an_appcast_wins() {
        let xml = "<item><sparkle:version>1.0.0-beta.9</sparkle:version></item>\
                   <item><sparkle:version> 1.0.0-beta.10 </sparkle:version></item>\
                   <item><sparkle:version>1.0.0-beta.2</sparkle:version></item>";
        assert_eq!(from_appcast(xml).map(|f| f.version).as_deref(), Some("1.0.0-beta.10"));
        assert_eq!(from_appcast("<rss/>"), None);
    }

    #[test]
    fn an_appcast_offers_only_this_machines_build() {
        let item = |version: &str, os: &str| {
            format!("<item><sparkle:version>{version}</sparkle:version><enclosure sparkle:os=\"{os}\"/></item>")
        };
        let xml = [item("1.0.0", "windows-x64"), item("1.1.0", "windows-arm64"), item("1.2.0", "windows-x86")].concat();
        let mine = match appcast_os() {
            "windows-arm64" => "1.1.0",
            "windows-x86" => "1.2.0",
            _ => "1.0.0",
        };
        assert_eq!(from_appcast(&xml).map(|f| f.version).as_deref(), Some(mine));
    }

    /// An item as flaq.dev writes it, its description escaped once more.
    const ITEM: &str = "<item><title>Flaq 1.0.0-beta.13</title>\
        <sparkle:version>1.0.0-beta.13</sparkle:version>\
        <description>&lt;h3&gt;New features:&lt;/h3&gt;\n&lt;ul&gt;\n\
        &lt;li&gt;Desktop app: ARM builds for Linux &amp;amp; Windows&lt;/li&gt;\n\
        &lt;li&gt;Desktop app: updates follow the computer&amp;#x27;s own processor&lt;/li&gt;\n\
        &lt;/ul&gt;</description>\
        <enclosure url=\"https://flaq.dev/windows/16/Flaq-1.0.0-beta.13-x86_64.msi\" length=\"41504768\" \
        type=\"application/x-msi\" sparkle:edSignature=\"0nE//lfYA5uI==\" sparkle:installerArguments=\"/passive\"/>\
        </item>";

    #[test]
    fn an_appcast_item_has_its_installer_and_notes() {
        let found = from_appcast(ITEM).expect("an item");
        let file = found.file.expect("its installer");
        assert_eq!(file.url, "https://flaq.dev/windows/16/Flaq-1.0.0-beta.13-x86_64.msi");
        assert_eq!((file.length, file.check), (41504768, Check::Signed("0nE//lfYA5uI==".into())));
        assert_eq!(
            found.notes,
            [
                Note::Heading("New features".into()),
                Note::Item("Desktop app: ARM builds for Linux & Windows".into()),
                Note::Item("Desktop app: updates follow the computer's own processor".into()),
            ]
        );
        assert_eq!(notes_in(ITEM, "1.0.0-beta.13"), found.notes);
        assert!(notes_in(ITEM, "1.0.0-beta.12").is_empty());
    }

    #[test]
    fn an_unsigned_installer_is_none() {
        let unsigned = ITEM.replace(" sparkle:edSignature=\"0nE//lfYA5uI==\"", "");
        assert_eq!(from_appcast(&unsigned).and_then(|f| f.file), None);
        let plain = ITEM.replace("https://", "http://");
        assert_eq!(from_appcast(&plain).and_then(|f| f.file), None);
    }
}
