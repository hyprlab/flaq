//! Where the saved sessions live between runs: one for each server signed
//! in to, which one was on screen, and the app's theme, in accounts.json, a file only this
//! user can read in the platform's config directory. The session.json of
//! the versions that held one server is taken over the first time.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::session::Saved;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Accounts {
    /// The server shown when the app opens.
    pub active: Option<String>,
    /// In the order the rail lists them.
    pub sessions: Vec<Saved>,
    /// light, dark or system (or empty: system). The app's own, the same
    /// whichever server is on screen.
    pub theme: String,
    /// Show link previews turned off in App settings: none are made for
    /// your messages, and none are shown.
    pub link_previews_off: bool,
    /// Flaq Connects added in App settings, beside the built-in one
    /// (crate::reach::DEFAULT_CONNECT), where typed names are looked up.
    pub connects: Vec<String>,
    /// The account's home, once signed in at one (docs/IDENTITY.md): it
    /// signs this app in to the account's other servers.
    pub home: Option<crate::home::Home>,
    /// The app's preferences from App settings, kept on this computer.
    pub prefs: Prefs,
    /// Folders on the rail: each a name, a color and its servers' addresses.
    pub folders: Vec<Folder>,
}

/// What App settings chooses beyond the theme; each false or empty to start.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub notifications_off: bool,
    pub sounds_off: bool,
    /// Messages without pictures beside them, each on a line with its time.
    pub compact: bool,
    pub reduced_motion: bool,
    pub role_colors_off: bool,
    /// A language tag, or empty for the computer's.
    pub language: String,
    pub start_at_login: bool,
    /// The window's close button minimizes it instead, so notifications go on.
    pub keep_running: bool,
    /// Email addresses and server addresses hidden, for sharing the screen.
    pub streamer_mode: bool,
    /// Copy ID in menus.
    pub developer_mode: bool,
    /// The whole window's zoom, and the chat's text size, as shares of the
    /// usual (0: the usual).
    pub zoom: f32,
    pub chat_size: f32,
    /// Keys chosen for the app's shortcuts, by action (keybinds.rs).
    pub keys: std::collections::BTreeMap<String, String>,
    /// No looking for a newer Flaq on flaq.dev every few hours.
    pub updates_off: bool,
    /// No downloading a newer Flaq by itself: the app asks first.
    pub updates_manual: bool,
    /// The version "Skip this version" passed over.
    pub skipped_update: String,
    /// App settings > Voice & Video, and your own mute and deafen.
    pub voice: Voice,
}

/// How calls sound (App settings > Voice & Video), kept across calls as
/// Discord keeps them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Voice {
    /// Devices by name; empty for the computer's default (the first camera).
    pub input_device: String,
    pub output_device: String,
    pub camera_device: String,
    /// Behind you on camera: "" for nothing, "blur", one of the app's own
    /// pictures by name, or "custom" for the one you chose.
    pub video_background: String,
    /// Shares of the usual: 1.0 is 100%, up to 2.0.
    pub input_volume: f32,
    pub output_volume: f32,
    pub push_to_talk: bool,
    /// How long the microphone stays open after the key is let go.
    pub release_ms: u32,
    /// Voice activity: the sensitivity worked out, or set by hand in dB.
    pub auto_sensitivity: bool,
    pub sensitivity_db: f32,
    pub echo_cancellation: bool,
    pub noise_suppression: bool,
    pub auto_gain: bool,
    /// Join, leave, mute and deafen sounds off.
    pub call_sounds_off: bool,
    pub muted: bool,
    pub deafened: bool,
    /// Each person's volume, by "<server>|<user id>": 0.0 to 2.0.
    pub volumes: std::collections::BTreeMap<String, f32>,
    /// People muted for you alone, by "<server>|<user id>".
    pub hushed: std::collections::BTreeSet<String>,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            input_device: String::new(),
            output_device: String::new(),
            camera_device: String::new(),
            video_background: String::new(),
            input_volume: 1.0,
            output_volume: 1.0,
            push_to_talk: false,
            release_ms: 20,
            auto_sensitivity: true,
            sensitivity_db: -50.0,
            echo_cancellation: true,
            noise_suppression: true,
            auto_gain: true,
            call_sounds_off: false,
            muted: false,
            deafened: false,
            volumes: Default::default(),
            hushed: Default::default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folder {
    pub name: String,
    /// 0xRRGGBB, or 0 for none.
    pub color: i64,
    pub servers: Vec<String>,
    /// Opened on the rail, showing its servers.
    pub open: bool,
}

impl Accounts {
    /// Keeps `saved`, in place of an earlier session on its server, and
    /// makes it the one shown.
    pub fn put(&mut self, saved: Saved) {
        self.active = Some(saved.server.clone());
        self.keep(saved);
    }

    /// Keeps `saved` in place of the session on its server, or after the
    /// others, leaving the one shown as it is.
    pub fn keep(&mut self, saved: Saved) {
        match self.sessions.iter_mut().find(|s| s.server == saved.server) {
            Some(old) => *old = saved,
            None => self.sessions.push(saved),
        }
    }

    /// Forgets a server's session, and the keys pinned with it.
    pub fn remove(&mut self, server: &str) {
        for s in self.sessions.iter().filter(|s| s.server == server) {
            crate::trust::forget(&s.server, s.user_id);
        }
        self.sessions.retain(|s| s.server != server);
        if self.home.as_ref().is_some_and(|h| h.server == server) {
            self.home = None; // signed out of the home: it signs this app in nowhere now
        }
        if self.active.as_deref() == Some(server) {
            self.active = self.sessions.first().map(|s| s.server.clone());
        }
    }
}

/// The app's config directory, where everything it keeps lives. On Windows
/// it is the local one, never the roaming one a network may copy elsewhere:
/// the keys in it belong to this computer. Elsewhere the two are the same.
/// `FLAQ_CONFIG_DIR` puts it elsewhere, for a copy run apart from the
/// person's own (tools/desktop-shots.py).
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("FLAQ_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    Some(directories::ProjectDirs::from("org", "Hyprlab", "Flaq")?.config_local_dir().to_path_buf())
}

/// Writes `bytes` to `path` so only this user can read it. On Windows the
/// file takes its folder's access list, which in the user's AppData already
/// leaves out everyone but the user, the system and administrators.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}

pub fn load() -> Accounts {
    let Some(dir) = config_dir() else { return Accounts::default() };
    if let Some(accounts) = fs::read(dir.join("accounts.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        return accounts;
    }
    let old: Option<Saved> = fs::read(dir.join("session.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let mut accounts = Accounts::default();
    if let Some(old) = old {
        accounts.put(old);
        if save(&accounts).is_ok() {
            let _ = fs::remove_file(dir.join("session.json"));
        }
    }
    accounts
}

pub fn save(accounts: &Accounts) -> std::io::Result<()> {
    let dir = config_dir().ok_or_else(|| std::io::Error::other("no config directory"))?;
    fs::create_dir_all(&dir)?;
    write_private(&dir.join("accounts.json"), &serde_json::to_vec(accounts).expect("the accounts serialize"))
}
