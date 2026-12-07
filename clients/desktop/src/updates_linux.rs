//! Updating an AppImage (updates.rs): flaq.dev's zsync file for the newest
//! one names it, its size and its SHA-1. The new image downloads beside the
//! running one, which it replaces only once it matches both, then the app
//! starts again from it. The running copy goes on from its own mount until
//! then, and the desktop entry, the start at sign-in and any shortcut keep
//! working, since the path stays the same.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use gpui_kit::App;
use sha1::{Digest, Sha1};

use crate::io::io;
use crate::updates::{File, Found, Step, beta, fetch, from_zsync, newer, set_step};

/// The zsync file of a channel's AppImage for this machine: x86_64 or
/// aarch64, so an ARM computer is never offered the Intel/AMD build.
fn feed(channel: &str) -> String {
    format!("https://flaq.dev/download/{channel}Flaq-{}.AppImage.zsync", std::env::consts::ARCH)
}

/// The newest AppImage on the app's channel: a beta reads both.
pub async fn latest() -> Result<Option<Found>, String> {
    let channels: &[&str] = if beta() { &["", "beta/"] } else { &[""] };
    let mut best: Option<Found> = None;
    for channel in channels {
        let Some(found) = fetch(&feed(channel)).await?.as_deref().and_then(from_zsync) else { continue };
        if best.as_ref().is_none_or(|b| newer(&b.version, &found.version)) {
            best = Some(found);
        }
    }
    Ok(best)
}

fn image() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from)
}

/// Downloads `file` in place of the running AppImage, showing how far it is.
pub fn download(file: File, cx: &mut App) {
    set_step(Step::Getting(0), cx);
    let done = Arc::new(AtomicU8::new(0));
    let task = io(fetch_into(file, done.clone()));
    cx.spawn(async move |cx| {
        let step = match task.await {
            Ok(()) => Step::Ready,
            Err(why) => Step::Failed(why),
        };
        cx.update(|cx| set_step(step, cx));
    })
    .detach();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let going = cx.update(|cx| {
                let going = matches!(crate::updates::state(cx).step, Step::Getting(_));
                if going {
                    set_step(Step::Getting(done.load(Ordering::Relaxed)), cx);
                }
                going
            });
            if !going {
                break;
            }
        }
    })
    .detach();
}

async fn fetch_into(file: File, done: Arc<AtomicU8>) -> Result<(), String> {
    let image = image().ok_or_else(|| tr!("Only the AppImage updates itself."))?;
    let name = image.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let part = image.with_file_name(format!(".{name}.update"));
    let got = write_part(&file, &part, &done).await;
    let checked = got.and_then(|hash| {
        if hash == file.sha1 {
            Ok(())
        } else {
            Err(tr!("The download didn't match what flaq.dev published, so it wasn't used. Try again."))
        }
    });
    let placed = checked.and_then(|()| place(&part, &image));
    if placed.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    placed
}

/// Downloads `file` to `part`: the SHA-1 of what came, in hex.
async fn write_part(file: &File, part: &Path, done: &AtomicU8) -> Result<String, String> {
    let stopped = |err: reqwest::Error| {
        eprintln!("flaq: updates: {}: {err}", file.url);
        tr!("The download from flaq.dev stopped. Try again.")
    };
    let unwritable =
        |err: std::io::Error| tr!("Flaq couldn't write beside {path}: {err}", path = part.display(), err = err);
    let mut resp =
        crate::updates::client().get(&file.url).send().await.and_then(|r| r.error_for_status()).map_err(stopped)?;
    let mut out = std::fs::File::create(part).map_err(unwritable)?;
    let (mut hash, mut got) = (Sha1::new(), 0u64);
    while let Some(chunk) = resp.chunk().await.map_err(stopped)? {
        hash.update(&chunk);
        out.write_all(&chunk).map_err(unwritable)?;
        got += chunk.len() as u64;
        done.store((got * 100 / file.length.max(1)).min(100) as u8, Ordering::Relaxed);
    }
    out.sync_all().map_err(unwritable)?;
    if got != file.length {
        return Err(tr!("The download from flaq.dev stopped. Try again."));
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Makes the downloaded image runnable and puts it where the running one is.
fn place(part: &Path, image: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let failed = |err: std::io::Error| tr!("Flaq couldn't replace {path}: {err}", path = image.display(), err = err);
    std::fs::set_permissions(part, std::fs::Permissions::from_mode(0o755)).map_err(failed)?;
    std::fs::rename(part, image).map_err(failed)
}

/// Starts the updated AppImage once this copy has quit.
pub fn restart(cx: &mut App) {
    if let Some(image) = image() {
        cx.set_restart_path(image);
        cx.restart();
    }
}
