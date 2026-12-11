//! Getting an update (updates.rs): the new version downloads in the
//! background to where it waits to be installed, and is kept only once it
//! checks out: an AppImage by the size and SHA-1 in flaq.dev's zsync file,
//! a Windows installer by flaq.dev's signature.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use base64::Engine;
use gpui_kit::App;
use sha1::{Digest, Sha1};

use crate::io::io;
use crate::updates::{Check, File, Step, set_step, state};

/// flaq.dev's update key (Flatout's Repository > Signing): only installers
/// it signed are run. It never changes without every Windows install being
/// told by an update signed with the old one.
const KEY: &str = "8B+5nlLt8vnK8HollV4nHbg2rDKLm4GTLPYYPtOf2n4=";

/// Downloads `file` to `to`, showing how far it is; Ready once it checks out.
pub fn download(file: File, to: PathBuf, cx: &mut App) {
    set_step(Step::Getting(0), cx);
    let done = Arc::new(AtomicU8::new(0));
    let task = io(fetch_into(file, to, done.clone()));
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
                let going = matches!(state(cx).step, Step::Getting(_));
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

async fn fetch_into(file: File, to: PathBuf, done: Arc<AtomicU8>) -> Result<(), String> {
    let sha1 = write_part(&file, &to, &done).await;
    let checked = sha1.and_then(|sha1| {
        if checks_out(&file.check, &to, &sha1) {
            Ok(())
        } else {
            Err(tr!("The download didn't match what flaq.dev published, so it wasn't used. Try again."))
        }
    });
    if checked.is_err() {
        let _ = std::fs::remove_file(&to);
    }
    checked
}

/// Downloads `file` to `part`: the SHA-1 of what came, in hex.
async fn write_part(file: &File, part: &Path, done: &AtomicU8) -> Result<String, String> {
    let stopped = |err: reqwest::Error| {
        eprintln!("flaq: updates: {}: {err}", file.url);
        tr!("The download from flaq.dev stopped. Try again.")
    };
    let unwritable = |err: std::io::Error| tr!("Flaq couldn't write {path}: {err}", path = part.display(), err = err);
    let mut resp =
        crate::updates::client().get(&file.url).send().await.and_then(|r| r.error_for_status()).map_err(stopped)?;
    if let Some(folder) = part.parent() {
        std::fs::create_dir_all(folder).map_err(unwritable)?;
    }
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

/// Whether what came at `part`, with this SHA-1, is what flaq.dev published.
fn checks_out(check: &Check, part: &Path, sha1: &str) -> bool {
    match check {
        Check::Sha1(want) => want == sha1,
        Check::Signed(signature) => std::fs::read(part).is_ok_and(|data| signed(KEY, &data, signature)),
    }
}

/// Whether `signature` (Ed25519, in base64, as Sparkle's feeds carry it)
/// is `key`'s over `data`.
fn signed(key: &str, data: &[u8], signature: &str) -> bool {
    let b64 = base64::engine::general_purpose::STANDARD;
    let (Ok(key), Ok(signature)) = (b64.decode(key), b64.decode(signature)) else { return false };
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key).verify(data, &signature).is_ok()
}

#[cfg(test)]
mod tests {
    use super::signed;

    /// A key and its signature over "Flaq", made with Python's
    /// cryptography; flaq.dev signs a whole installer the same way.
    const KEY: &str = "ocjlhvu6choaT4qFDGCCbiY9coY4ZlJBRA2ZeuAs/qY=";
    const SIGNATURE: &str = "HcS6sqaUvWEFwueNuPe8vBUMZXLjhfgcdEeRkZRSgabitqfoTyPQ1mcdcn2tZmiadUdbgSSK7n+EoNidPViyDQ==";

    #[test]
    fn only_the_keys_own_signature_passes() {
        assert!(signed(KEY, b"Flaq", SIGNATURE));
        assert!(!signed(KEY, b"Flaw", SIGNATURE));
        assert!(!signed(super::KEY, b"Flaq", SIGNATURE));
        assert!(!signed(KEY, b"Flaq", "not base64"));
    }
}
