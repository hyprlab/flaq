//! Updating an AppImage (updates.rs): flaq.dev's zsync file for the newest
//! one names it, its size and its SHA-1, and the feed carries its notes.
//! The new image downloads beside the running one (update_get.rs) and
//! takes its place on a restart, or as the app quits. The running copy
//! goes on from its own mount until then, and the desktop entry, the start
//! at sign-in and any shortcut keep working, since the path stays the same.

use std::path::{Path, PathBuf};

use gpui_kit::App;

use crate::update_feed::{from_zsync, notes_in};
use crate::updates::{Found, Step, appcast, beta, fetch, newer, set_step};

/// The zsync file of a channel's AppImage for this machine: x86_64 or
/// aarch64, so an ARM computer is never offered the Intel/AMD build.
fn feed(channel: &str) -> String {
    format!("https://flaq.dev/download/{channel}Flaq-{}.AppImage.zsync", std::env::consts::ARCH)
}

/// The newest AppImage on the app's channel (a beta reads both), with its
/// notes when the feed has them.
pub async fn latest() -> Result<Option<Found>, String> {
    let channels: &[&str] = if beta() { &["", "beta/"] } else { &[""] };
    let mut best: Option<Found> = None;
    for channel in channels {
        let Some(found) = fetch(&feed(channel)).await?.as_deref().and_then(from_zsync) else { continue };
        if best.as_ref().is_none_or(|b| newer(&b.version, &found.version)) {
            best = Some(found);
        }
    }
    if let Some(found) = best.as_mut()
        && let Ok(Some(xml)) = fetch(appcast()).await
    {
        found.notes = notes_in(&String::from_utf8_lossy(&xml), &found.version);
    }
    Ok(best)
}

fn image() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from)
}

pub fn installable() -> bool {
    image().is_some()
}

/// Beside the running image, on the same disk, so it moves in at once.
pub fn staged(_version: &str) -> Option<PathBuf> {
    let image = image()?;
    let name = image.file_name()?.to_string_lossy().into_owned();
    Some(image.with_file_name(format!(".{name}.update")))
}

/// Puts the downloaded image in place and starts again from it.
pub fn install_now(staged: PathBuf, cx: &mut App) {
    match place(&staged) {
        Ok(image) => {
            cx.set_restart_path(image);
            cx.restart();
        }
        Err(why) => set_step(Step::Failed(why), cx),
    }
}

/// Puts the downloaded image in place, for the next start.
pub fn install_at_quit(staged: PathBuf) {
    if let Err(why) = place(&staged) {
        eprintln!("flaq: updates: {why}");
    }
}

/// Removes a download that wasn't installed.
pub fn clear() {
    if let Some(staged) = staged("") {
        let _ = std::fs::remove_file(staged);
    }
}

/// Makes the downloaded image runnable and puts it where the running one is.
fn place(staged: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::PermissionsExt;
    let image = image().ok_or_else(|| tr!("Only the AppImage updates itself."))?;
    let failed = |err: std::io::Error| tr!("Flaq couldn't replace {path}: {err}", path = image.display(), err = err);
    std::fs::set_permissions(staged, std::fs::Permissions::from_mode(0o755)).map_err(failed)?;
    std::fs::rename(staged, &image).map_err(failed)?;
    Ok(image)
}
