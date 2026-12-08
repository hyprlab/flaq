//! Updating on Windows (updates.rs): the feed names the newest installer
//! for this machine's processor, with flaq.dev's signature over it and its
//! notes. It downloads to the temporary folder and is kept only when the
//! signature checks out (update_get.rs). Restarting into it runs it with a
//! progress bar and the app quits; the installer closes what is left,
//! installs, and opens the app again (flaq.wxs). At quit it runs silently
//! instead, leaving the app closed. Only the installed app updates itself:
//! a copy run from cargo sends you to flaq.dev.

use std::path::{Path, PathBuf};

use gpui_kit::App;

use crate::update_feed::from_appcast;
use crate::updates::{Found, Step, appcast, fetch, set_step};

/// The newest version the app's feed offers this machine.
pub async fn latest() -> Result<Option<Found>, String> {
    let xml = fetch(appcast()).await?.unwrap_or_default();
    Ok(from_appcast(&String::from_utf8_lossy(&xml)))
}

/// Whether this is the installed app, where the installer puts it.
pub fn installable() -> bool {
    let (Ok(exe), Some(local)) = (std::env::current_exe(), std::env::var_os("LOCALAPPDATA")) else { return false };
    let installed = PathBuf::from(local).join("Programs").join("Flaq").join("flaq.exe");
    exe.to_string_lossy().eq_ignore_ascii_case(&installed.to_string_lossy())
}

fn folder() -> PathBuf {
    std::env::temp_dir().join("Flaq-update")
}

pub fn staged(version: &str) -> Option<PathBuf> {
    Some(folder().join(format!("Flaq-{version}.msi")))
}

/// Runs the installer, showing its progress, and quits for it.
pub fn install_now(staged: PathBuf, cx: &mut App) {
    match run(&staged, "/passive") {
        Ok(()) => cx.quit(),
        Err(why) => set_step(Step::Failed(why), cx),
    }
}

/// Runs the installer silently as the app quits; it opens nothing after.
pub fn install_at_quit(staged: PathBuf) {
    if let Err(why) = run(&staged, "/qn") {
        eprintln!("flaq: updates: {why}");
    }
}

/// Removes a download that wasn't installed.
pub fn clear() {
    let _ = std::fs::remove_dir_all(folder());
}

fn run(msi: &Path, ui: &str) -> Result<(), String> {
    std::process::Command::new("msiexec")
        .arg("/i")
        .arg(msi)
        .arg(ui)
        .spawn()
        .map(drop)
        .map_err(|err| tr!("Windows couldn't start the installer: {err}", err = err))
}
