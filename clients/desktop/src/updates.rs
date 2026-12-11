//! Updates, as Sparkle does them. Every few hours, unless App settings
//! says not to, the app asks flaq.dev for the newest Flaq on its channel (a
//! beta follows the betas and the stable releases, a stable release the
//! stable ones). A newer one downloads in the background and is checked
//! (update_get.rs), then a prompt offers to restart into it now, later, or
//! never for that version (update_prompt.rs); later, it installs when the
//! app quits. Downloading by itself can be turned off, and then the prompt
//! comes first. An AppImage takes the new one's place (updates_linux.rs);
//! on Windows the installer runs (updates_windows.rs). The rail, App
//! settings > About, and a server running a newer Flaq say so too
//! (update_ui.rs). A copy that can't update itself, such as one run from
//! cargo, opens flaq.dev's downloads instead. A build between releases
//! (0.0.0) does none of this.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{App, Global};

use crate::io::io;
use crate::prefs::prefs;
#[cfg(target_os = "linux")]
use crate::updates_linux as platform;
#[cfg(target_os = "windows")]
use crate::updates_windows as platform;

/// Elsewhere, the app doesn't update itself.
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod platform {
    use std::path::PathBuf;

    use gpui_kit::App;

    pub async fn latest() -> Result<Option<super::Found>, String> {
        Ok(None)
    }
    pub fn installable() -> bool {
        false
    }
    pub fn staged(_: &str) -> Option<PathBuf> {
        None
    }
    pub fn install_now(_: PathBuf, _: &mut App) {}
    pub fn install_at_quit(_: PathBuf) {}
    pub fn clear() {}
}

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
    /// Downloading, with the share done in percent.
    Getting(u8),
    /// Downloaded and checked: it installs on a restart, or at quit.
    Ready,
    /// Being installed, as the app restarts into it.
    Installing,
    Failed(String),
}

/// The newest Flaq on the app's channel.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub version: String,
    /// What to download: an AppImage, or a Windows installer.
    pub file: Option<File>,
    /// What it changes, from flaq.dev's feed.
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub url: String,
    pub length: u64,
    pub check: Check,
}

/// How a download is known to be what flaq.dev published.
#[derive(Clone, Debug, PartialEq)]
pub enum Check {
    /// Its SHA-1 in hex, from flaq.dev over HTTPS (an AppImage).
    Sha1(String),
    /// flaq.dev's Ed25519 signature over it, in base64 (an installer).
    Signed(String),
}

/// A line of a release's notes.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Heading(String),
    Item(String),
}

#[derive(Default)]
pub struct Updates {
    /// The newest Flaq, once found newer than this app.
    pub found: Option<Found>,
    pub step: Step,
    /// The servers whose "newer Flaq" notice was closed, by address and
    /// the version it named.
    pub hidden: HashSet<(String, String)>,
    /// The version whose prompt was put away ("Later") while the app runs.
    pub later: Option<String>,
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

/// Where the feed is: the beta one carries the stable releases too.
pub fn appcast() -> &'static str {
    if beta() { "https://flaq.dev/winsparkle/appcast-beta.xml" } else { "https://flaq.dev/winsparkle/appcast.xml" }
}

/// Starts looking for updates in the background, every few hours, and
/// installs a downloaded one as the app quits.
pub fn start(cx: &mut App) {
    cx.set_global(Updates::default());
    // A download no quit installed comes again, newer perhaps.
    platform::clear();
    cx.on_app_quit(|cx| {
        match state(cx).step {
            Step::Ready if !skipped(cx) => staged(cx).into_iter().for_each(platform::install_at_quit),
            Step::Installing => {}
            _ => platform::clear(),
        }
        async {}
    })
    .detach();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST).await;
        loop {
            cx.update(|cx| {
                if !dev() && !prefs(cx).updates_off {
                    check(cx);
                }
            });
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
}

/// Asks flaq.dev for the newest Flaq now, and downloads it if it may.
pub fn check(cx: &mut App) {
    if matches!(state(cx).step, Step::Checking | Step::Getting(_) | Step::Ready | Step::Installing) {
        return;
    }
    change(cx, |u| u.step = Step::Checking);
    cx.spawn(async move |cx| {
        let got = io(platform::latest()).await.map(|newest| newest.filter(|f| newer_than_app(&f.version)));
        cx.update(|cx| {
            change(cx, |u| match got {
                Ok(found) => {
                    u.step = if found.is_some() { Step::Idle } else { Step::UpToDate };
                    u.found = found;
                }
                Err(why) => u.step = Step::CheckFailed(why),
            });
            get_if_due(cx);
        });
    })
    .detach();
}

/// Downloads what was found, unless it's skipped or the app is to ask
/// first; called again when App settings allows it.
pub fn get_if_due(cx: &mut App) {
    let due = state(cx).step == Step::Idle && state(cx).found.is_some() && !skipped(cx);
    if due && background(cx) {
        get(cx);
    }
}

/// Whether updates download by themselves.
pub fn background(cx: &App) -> bool {
    can_install() && !prefs(cx).updates_manual
}

fn get(cx: &mut App) {
    let Some(found) = state(cx).found.clone() else { return };
    match (found.file, platform::staged(&found.version)) {
        (Some(file), Some(to)) => crate::update_get::download(file, to, cx),
        _ => cx.open_url(DOWNLOADS),
    }
}

/// Where the found version waits to be installed.
fn staged(cx: &App) -> Option<PathBuf> {
    platform::staged(&state(cx).found.as_ref()?.version)
}

/// Whether the found version is the one App settings skips.
pub fn skipped(cx: &App) -> bool {
    state(cx).found.as_ref().is_some_and(|f| f.version == prefs(cx).skipped_update)
}

/// Whether this copy updates itself, rather than sending you to flaq.dev.
pub fn can_install() -> bool {
    platform::installable()
}

/// Updates the app: downloads the new version, or restarts into the
/// downloaded one; opens flaq.dev where the app can't.
pub fn install(cx: &mut App) {
    if state(cx).found.is_none() || !can_install() {
        cx.open_url(DOWNLOADS);
        return;
    }
    match state(cx).step {
        Step::Ready => {
            let Some(to) = staged(cx) else { return };
            set_step(Step::Installing, cx);
            platform::install_now(to, cx);
        }
        Step::Getting(_) | Step::Installing => {}
        _ => get(cx),
    }
}

/// Puts the prompt for `version` away while the app runs.
pub fn later(version: String, cx: &mut App) {
    change(cx, |u| u.later = Some(version));
}

/// After the found version is skipped: its download goes.
pub fn forget(cx: &mut App) {
    if state(cx).step == Step::Ready {
        platform::clear();
        set_step(Step::Idle, cx);
    }
}

/// Shows the step an update has reached.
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
}
