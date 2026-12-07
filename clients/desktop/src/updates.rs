//! Updates. Every few hours, unless App settings says not to, the app asks
//! flaq.dev for the newest Flaq on its channel (a beta follows the betas and
//! the stable releases, a stable release the stable ones), and says when
//! there is a newer one: on the rail, in App settings > About, and over a
//! server's conversations when the server runs a newer Flaq than the app,
//! whose features the app lacks (update_ui.rs). Updating is a click: an
//! AppImage downloads the new one, checks it against flaq.dev's zsync file,
//! takes its place and starts again (updates_linux.rs); on Windows
//! WinSparkle installs it, checking flaq.dev's signature
//! (updates_windows.rs). A copy that can't update itself, such as one run
//! from cargo, opens flaq.dev's downloads instead. A build between releases
//! (0.0.0) does none of this.

use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::{App, Global};

use crate::io::io;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Where Flaq is downloaded, for a copy that can't update itself.
pub const DOWNLOADS: &str = "https://flaq.dev/";
/// The first look, once the app is up, and the time between looks.
const FIRST: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Step {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// The look failed: why, for a person.
    CheckFailed(String),
    /// Downloading, with the share done in percent (on Windows,
    /// WinSparkle shows its own).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Getting(u8),
    /// Downloaded, in place: starting again finishes it.
    Ready,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Failed(String),
}

/// The newest Flaq on the app's channel.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub version: String,
    /// The AppImage, from the zsync file (Linux).
    pub file: Option<File>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub url: String,
    pub sha1: String,
    pub length: u64,
}

#[derive(Default)]
pub struct Updates {
    /// The newest Flaq, once found newer than this app.
    pub found: Option<Found>,
    pub step: Step,
    /// The servers whose "newer Flaq" notice was closed, by address and
    /// the version it named.
    pub hidden: HashSet<(String, String)>,
}

impl Global for Updates {}

/// Whether `version` is newer than `than`, as SemVer orders them; anything
/// that isn't a version counts as older.
pub fn newer(than: &str, version: &str) -> bool {
    match (semver::Version::parse(version), semver::Version::parse(than)) {
        (Ok(a), Ok(b)) => a > b,
        _ => false,
    }
}

/// Whether `version` is newer than this app.
pub fn newer_than_app(version: &str) -> bool {
    !dev() && newer(VERSION, version)
}

/// A build from main between releases (0.0.0), newer than any: it neither
/// looks for updates nor says a server is newer.
pub fn dev() -> bool {
    VERSION == "0.0.0"
}

/// A beta follows the betas too.
#[cfg_attr(not(any(target_os = "linux", target_os = "windows")), allow(dead_code))]
pub fn beta() -> bool {
    VERSION.contains('-')
}

/// What a release changed, on its release page.
pub fn notes(version: &str) -> String {
    format!("https://github.com/hyprlab/flaq/releases/tag/v{version}")
}

pub fn state(cx: &App) -> &Updates {
    cx.global::<Updates>()
}

fn change(cx: &mut App, f: impl FnOnce(&mut Updates)) {
    f(cx.global_mut::<Updates>());
    cx.refresh_windows();
}

/// Starts looking for updates in the background, every few hours.
pub fn start(cx: &mut App) {
    cx.set_global(Updates::default());
    #[cfg(target_os = "windows")]
    crate::updates_windows::start(cx);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST).await;
        loop {
            cx.update(|cx| {
                if !dev() && !crate::prefs::prefs(cx).updates_off {
                    check(cx);
                }
            });
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
}

/// Asks flaq.dev for the newest Flaq now.
pub fn check(cx: &mut App) {
    if matches!(state(cx).step, Step::Checking | Step::Getting(_) | Step::Ready) {
        return;
    }
    change(cx, |u| u.step = Step::Checking);
    cx.spawn(async move |cx| {
        let got = io(latest()).await;
        cx.update(|cx| {
            change(cx, |u| match got {
                Ok(found) => {
                    u.step = if found.is_some() { Step::Idle } else { Step::UpToDate };
                    u.found = found;
                }
                Err(why) => u.step = Step::CheckFailed(why),
            });
        });
    })
    .detach();
}

/// The newest Flaq on the app's channel, if newer than the app.
async fn latest() -> Result<Option<Found>, String> {
    #[cfg(target_os = "linux")]
    let newest = crate::updates_linux::latest().await?;
    #[cfg(target_os = "windows")]
    let newest = crate::updates_windows::latest().await?;
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    let newest: Option<Found> = None;
    Ok(newest.filter(|f| newer_than_app(&f.version)))
}

/// Whether this copy updates itself, rather than sending you to flaq.dev.
pub fn can_install() -> bool {
    #[cfg(target_os = "linux")]
    return std::env::var_os("APPIMAGE").is_some();
    #[cfg(target_os = "windows")]
    return crate::updates_windows::library().is_some();
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    false
}

/// Updates the app: downloads the new version, or starts the downloaded
/// one, or has WinSparkle install it; opens flaq.dev where the app can't.
pub fn install(cx: &mut App) {
    let Some(found) = state(cx).found.clone().filter(|_| can_install()) else {
        cx.open_url(DOWNLOADS);
        return;
    };
    #[cfg(target_os = "windows")]
    {
        let _ = found;
        crate::updates_windows::install();
    }
    #[cfg(target_os = "linux")]
    match state(cx).step {
        Step::Ready => crate::updates_linux::restart(cx),
        Step::Getting(_) => {}
        _ => match found.file {
            Some(file) => crate::updates_linux::download(file, cx),
            None => cx.open_url(DOWNLOADS),
        },
    }
}

/// Shows the step an update has reached.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn set_step(step: Step, cx: &mut App) {
    change(cx, |u| u.step = step);
}

/// Hides the notice over a server's conversations until the next version.
pub fn hide(server: String, version: String, cx: &mut App) {
    change(cx, |u| {
        u.hidden.insert((server, version));
    });
}

/// A file from flaq.dev, or None where there is none (404).
#[cfg_attr(not(any(target_os = "linux", target_os = "windows")), allow(dead_code))]
pub async fn fetch(url: &str) -> Result<Option<Vec<u8>>, String> {
    let unreachable = |err: reqwest::Error| {
        eprintln!("flaq: updates: {url}: {err}");
        tr!("flaq.dev couldn't be reached. Check your connection and try again.")
    };
    let resp = client().get(url).send().await.map_err(unreachable)?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let resp = resp.error_for_status().map_err(unreachable)?;
    Ok(Some(resp.bytes().await.map_err(unreachable)?.to_vec()))
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Flaq-Desktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .build()
        .unwrap_or_default()
}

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
    (url.starts_with("https://") && hex)
        .then(|| Found { version: version.to_owned(), file: Some(File { url, sha1, length }) })
}

/// What a WinSparkle feed calls this machine's processor (sparkle:os).
fn appcast_os() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "windows-arm64",
        "x86" => "windows-x86",
        _ => "windows-x64",
    }
}

/// The newest version a WinSparkle feed offers this machine: an item for
/// another processor is left out, as WinSparkle leaves it out.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn from_appcast(xml: &str) -> Option<String> {
    let mine = format!("{}\"", appcast_os());
    xml.split("<item>")
        .skip(1)
        .filter(|item| item.split_once("sparkle:os=\"").is_none_or(|(_, os)| os.starts_with(&mine)))
        .filter_map(|item| item.split_once("<sparkle:version>")?.1.split_once("</sparkle:version>"))
        .map(|(v, _)| v.trim())
        .filter_map(|v| semver::Version::parse(v).ok())
        .max()
        .map(|v| v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_order_as_semver_does() {
        assert!(newer("1.0.0-beta.9", "1.0.0-beta.10"));
        assert!(newer("1.0.0-beta.10", "1.0.0"));
        assert!(newer("1.0.0", "1.1.0-beta.1"));
        assert!(!newer("1.0.0", "1.0.0"));
        assert!(!newer("1.0.0", "1.0.0-beta.10"));
        assert!(!newer("1.0.0", "not a version"));
    }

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
        assert_eq!((file.sha1.as_str(), file.length), ("4da72e20f94df8bdd92116af4f814f5b5d4813dd", 42310136));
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
        assert_eq!(from_appcast(xml).as_deref(), Some("1.0.0-beta.10"));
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
        assert_eq!(from_appcast(&xml).as_deref(), Some(mine));
    }
}
