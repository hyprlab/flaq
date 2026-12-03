//! An AppImage enters the desktop's list of apps, as an installed app does.
//!
//! GNOME and other desktops find a window's icon, and the app that opens
//! `flaq://` links, through a desktop file named for the app's id
//! (org.hyprlab.Flaq). An AppImage carries its own only inside the image,
//! where no desktop looks, so its windows had a generic icon. On each start
//! it writes that file, pointing at wherever the image now is, to the
//! user's applications folder, and its icon to the user's icon theme. A file
//! that already says the same is left alone. Outside an AppImage nothing is
//! written: a package installs its own.

use std::path::{Path, PathBuf};

const APP_ID: &str = "org.hyprlab.Flaq";
const ENTRY: &str = include_str!("../packaging/linux/org.hyprlab.Flaq.desktop");
const ICON: &[u8] = include_bytes!("../assets/img/icon-512.png");

/// Writes the desktop file and icon in the background, if this is an AppImage.
pub fn integrate() {
    let Some(image) = std::env::var_os("APPIMAGE").map(PathBuf::from) else {
        return;
    };
    std::thread::spawn(move || {
        if let Err(err) = write_files(&image) {
            eprintln!("flaq: couldn't add Flaq to the desktop's apps: {err}");
        }
    });
}

fn write_files(image: &Path) -> std::io::Result<()> {
    let Some(data) = directories::BaseDirs::new().map(|d| d.data_dir().to_path_buf()) else {
        return Ok(());
    };
    let apps = data.join("applications");
    let theme = data.join("icons/hicolor");
    let icon = theme.join("512x512/apps").join(format!("{APP_ID}.png"));
    write_if_changed(&icon, ICON)?;
    outdate_cache(&theme, &icon)?;
    if write_if_changed(&apps.join(format!("{APP_ID}.desktop")), entry(image).as_bytes())? {
        // The link handler's cache; desktops that lack the tool read the folder.
        let _ = std::process::Command::new("update-desktop-database").arg(&apps).status();
    }
    Ok(())
}

/// The packaged desktop file, starting this image.
fn entry(image: &Path) -> String {
    let exec = format!("Exec={} %U", quoted(&image.to_string_lossy()));
    ENTRY
        .lines()
        .map(|line| if line.starts_with("Exec=") { exec.as_str() } else { line })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// A path as a desktop file's Exec takes it: in quotes, with `"`, `` ` ``,
/// `$` and `\` escaped, and `%` doubled.
pub fn quoted(path: &str) -> String {
    let mut out = String::from("\"");
    for ch in path.chars() {
        match ch {
            '"' | '`' | '$' | '\\' => out.extend(['\\', ch]),
            '%' => out.push_str("%%"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Has GTK pass over an icon cache made before the icon was written, as
/// another app's tool may leave: it trusts a cache no older than the theme's
/// folder (to the second), and one without the icon hid it. Touching the
/// folder outdates the cache, and GTK looks in the folders themselves.
fn outdate_cache(theme: &Path, icon: &Path) -> std::io::Result<()> {
    let secs = |p: &Path| -> std::io::Result<u64> {
        let at = std::fs::metadata(p)?.modified()?;
        Ok(at.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()))
    };
    let Ok(cache) = secs(&theme.join("icon-theme.cache")) else {
        return Ok(());
    };
    if cache >= secs(theme)? && cache < secs(icon)? {
        std::fs::File::open(theme)?.set_modified(std::time::SystemTime::now())?;
    }
    Ok(())
}

/// Writes `bytes` unless the file holds them already; whether it wrote.
fn write_if_changed(path: &Path, bytes: &[u8]) -> std::io::Result<bool> {
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, bytes)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_starts_the_image() {
        let text = entry(Path::new("/home/a b/Flaq $1.AppImage"));
        assert!(text.contains("\nExec=\"/home/a b/Flaq \\$1.AppImage\" %U\n"));
        assert!(text.contains("\nIcon=org.hyprlab.Flaq\n"));
        assert_eq!(text.matches("Exec=").count(), 1);
    }

    #[test]
    fn percent_signs_are_doubled() {
        assert_eq!(quoted("/x/100%.AppImage"), "\"/x/100%%.AppImage\"");
    }
}
