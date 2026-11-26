//! Where the saved session lives between runs: a file only this user can
//! read, in the platform's config directory.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use crate::session::Saved;

fn path() -> Option<PathBuf> {
    let dirs = directories::ProjectDirs::from("org", "Hyprlab", "Flaq")?;
    Some(dirs.config_dir().join("session.json"))
}

pub fn load() -> Option<Saved> {
    serde_json::from_slice(&fs::read(path()?).ok()?).ok()
}

pub fn save(saved: &Saved) -> std::io::Result<()> {
    let path = path().ok_or_else(|| std::io::Error::other("no config directory"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&path)?;
    file.write_all(&serde_json::to_vec(saved).expect("the session serializes"))
}

pub fn clear() {
    if let Some(path) = path() {
        let _ = fs::remove_file(path);
    }
}
