//! The H.264 decoder videos play with: Cisco's OpenH264, as Firefox uses
//! it. Cisco pays the H.264 patent royalties for the copies it builds and
//! hands out, not for copies built by others, so the app doesn't bundle one:
//! the first time a video plays, it downloads Cisco's own build for this
//! system, keeps it in its cache, and loads it only if its SHA-256 is one
//! of the builds the openh264 crate knows (`OpenH264API::from_blob_path`).

use std::io::Read;
use std::path::PathBuf;

use openh264::OpenH264API;

const VERSION: &str = "2.6.0";

/// Cisco's file for this system: (the name it's kept under, its address).
fn blob() -> Option<(String, String)> {
    let name = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => format!("libopenh264-{VERSION}-linux64.8.so"),
        ("linux", "aarch64") => format!("libopenh264-{VERSION}-linux-arm64.8.so"),
        ("windows", "x86_64") => format!("openh264-{VERSION}-win64.dll"),
        ("windows", "aarch64") => format!("openh264-{VERSION}-win-arm64.dll"),
        _ => return None,
    };
    let url = format!("https://ciscobinary.openh264.org/{name}.bz2");
    Some((name, url))
}

fn cache() -> Option<PathBuf> {
    let dir = directories::BaseDirs::new()?.cache_dir().join("flaq").join("openh264");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// The decoder's library, checked: from the cache, or fetched from Cisco first.
pub async fn library() -> Result<PathBuf, String> {
    let (name, url) = blob().ok_or_else(|| tr!("Videos can't play in the app on this kind of computer."))?;
    let path = cache().ok_or_else(|| tr!("No cache folder to keep the video decoder in."))?.join(&name);
    if !path.exists() {
        let fetched = reqwest::get(&url).await.and_then(|r| r.error_for_status());
        let packed = match fetched {
            Ok(resp) => resp.bytes().await.map_err(|e| e.to_string())?,
            Err(e) => return Err(tr!("Couldn't fetch the video decoder from Cisco: {error}", error = e.to_string())),
        };
        let mut plain = Vec::new();
        bzip2::read::BzDecoder::new(&packed[..]).read_to_end(&mut plain).map_err(|e| e.to_string())?;
        let part = path.with_extension("part");
        std::fs::write(&part, plain).map_err(|e| e.to_string())?;
        std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
    }
    match OpenH264API::from_blob_path(&path) {
        Ok(_) => Ok(path),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(tr!("The video decoder didn't check out: {error}", error = e.to_string()))
        }
    }
}
