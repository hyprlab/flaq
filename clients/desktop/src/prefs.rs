//! The app's preferences from App settings (flaq_core::vault::Prefs), kept
//! on this computer and read by the views through a global: notifications
//! and sounds, compact messages, reduced motion, role colors, language,
//! starting at sign-in, minimizing on close, streamer mode and developer
//! mode. Starting at sign-in writes the system's own entry for it.

use std::sync::atomic::{AtomicBool, Ordering};

use flaq_core::vault::Prefs;
use gpui_kit::{App, Global};

pub struct Now(pub Prefs);

/// The few read where no context is at hand (drawing a name, a message).
static ROLE_COLORS_OFF: AtomicBool = AtomicBool::new(false);
static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);
static COMPACT: AtomicBool = AtomicBool::new(false);
static DEVELOPER: AtomicBool = AtomicBool::new(false);
static STREAMER: AtomicBool = AtomicBool::new(false);

pub fn role_colors() -> bool {
    !ROLE_COLORS_OFF.load(Ordering::Relaxed)
}

pub fn reduced_motion() -> bool {
    REDUCED_MOTION.load(Ordering::Relaxed)
}

pub fn compact() -> bool {
    COMPACT.load(Ordering::Relaxed)
}

pub fn developer() -> bool {
    DEVELOPER.load(Ordering::Relaxed)
}

pub fn streamer() -> bool {
    STREAMER.load(Ordering::Relaxed)
}

impl Global for Now {}

/// The preferences as they stand.
pub fn prefs(cx: &App) -> &Prefs {
    &cx.global::<Now>().0
}

pub fn set(prefs: Prefs, cx: &mut App) {
    if !prefs.language.is_empty() {
        flaq_i18n::set_language(&prefs.language);
    } else {
        flaq_i18n::set_language(&flaq_i18n::system_language());
    }
    crate::zoom::set(prefs.zoom, prefs.chat_size);
    ROLE_COLORS_OFF.store(prefs.role_colors_off, Ordering::Relaxed);
    REDUCED_MOTION.store(prefs.reduced_motion, Ordering::Relaxed);
    // GPUI's own animations hold still too (motion.rs).
    cx.set_reduce_motion(prefs.reduced_motion);
    COMPACT.store(prefs.compact, Ordering::Relaxed);
    DEVELOPER.store(prefs.developer_mode, Ordering::Relaxed);
    STREAMER.store(prefs.streamer_mode, Ordering::Relaxed);
    cx.set_global(Now(prefs));
    cx.refresh_windows();
}

/// Starts Flaq when you sign in to the computer, or stops it.
pub fn start_at_login(on: bool) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let mut cmd = std::process::Command::new("reg");
        if on {
            let exe = std::env::current_exe()?;
            cmd.args(["add", key, "/v", "Flaq", "/t", "REG_SZ", "/f", "/d"]).arg(format!("\"{}\"", exe.display()));
        } else {
            cmd.args(["delete", key, "/v", "Flaq", "/f"]);
        }
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000).status().map(|_| ())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let Some(dir) = directories::BaseDirs::new().map(|d| d.config_dir().join("autostart")) else {
            return Ok(());
        };
        let file = dir.join("flaq.desktop");
        if !on {
            return match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        // An AppImage runs from a mount that changes each time: start the image itself.
        let exe = std::env::var_os("APPIMAGE").map(std::path::PathBuf::from).map_or_else(std::env::current_exe, Ok)?;
        std::fs::create_dir_all(&dir)?;
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Flaq\nExec=\"{}\"\nIcon=org.hyprlab.Flaq\nX-GNOME-Autostart-enabled=true\n",
            exe.display()
        );
        std::fs::write(file, entry)
    }
}
