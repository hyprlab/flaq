//! Push to talk while Flaq is in the background, as Discord has it: while
//! you're in a call with push to talk on, the key is watched outside the
//! window too. On Windows and X11 its state is read every 15 ms
//! (GetAsyncKeyState, XQueryKeymap). On Wayland, where no app may read the
//! keyboard, the desktop's GlobalShortcuts portal says when the shortcut
//! goes down and up; the desktop asks once to allow it, offering the key
//! from Keybinds, and its own settings change it after that. Where neither
//! is there, push to talk works while Flaq is in front.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::App;

/// The key is down, seen from outside the window.
static HELD: AtomicBool = AtomicBool::new(false);
/// The key to watch, while push to talk is wanted.
static WANTED: Mutex<Option<String>> = Mutex::new(None);
/// A watcher is running.
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn held() -> bool {
    HELD.load(Ordering::Relaxed)
}

/// Watches the key whenever a call starts or ends and the settings change.
pub fn init(cx: &mut App) {
    cx.observe_global::<crate::call::Calling>(follow).detach();
    cx.observe_global::<crate::prefs::Now>(follow).detach();
}

fn follow(cx: &mut App) {
    let forced =
        |call: &gpui_kit::Entity<crate::call::Call>| call.read(cx).engine.controls.forced_ptt.load(Ordering::Relaxed);
    let prefs = crate::prefs::prefs(cx);
    let wanted = crate::call::current(cx)
        .filter(|call| prefs.voice.push_to_talk || forced(call))
        .map(|_| crate::keybinds::key_of(&prefs.keys, "push_to_talk").to_owned());
    let mut now = WANTED.lock().unwrap();
    if *now == wanted {
        return;
    }
    *now = wanted;
    HELD.store(false, Ordering::Relaxed);
    if now.is_some() && !RUNNING.swap(true, Ordering::Relaxed) {
        start();
    }
}

/// The key wanted now, or None once push to talk isn't; the watcher stops
/// then. Asked under the lock `follow` takes, so it never stops just as
/// another key is wanted.
fn wanted_or_stop() -> Option<String> {
    let now = WANTED.lock().unwrap();
    if now.is_none() {
        RUNNING.store(false, Ordering::Relaxed);
        HELD.store(false, Ordering::Relaxed);
    }
    now.clone()
}

/// A keybind ("ctrl-shift-`") as its modifiers and its key.
struct Combo {
    mods: Vec<&'static str>,
    key: String,
}

fn parse(combo: &str) -> Combo {
    let (mods, key) = match combo.strip_suffix("--") {
        Some(mods) => (mods, "-"),
        None if combo == "-" => ("", "-"),
        None => combo.rsplit_once('-').unwrap_or(("", combo)),
    };
    let known = ["ctrl", "alt", "shift", "super"];
    let mods = mods.split('-').filter_map(|m| known.iter().find(|k| **k == m).copied()).collect();
    Combo { mods, key: key.to_owned() }
}

/// Keys by their name in a keybind: X's name for them and Windows' code.
const NAMED: [(&str, &str, u16); 26] = [
    ("`", "grave", 0xC0),
    ("-", "minus", 0xBD),
    ("=", "equal", 0xBB),
    ("[", "bracketleft", 0xDB),
    ("]", "bracketright", 0xDD),
    (";", "semicolon", 0xBA),
    ("'", "apostrophe", 0xDE),
    (",", "comma", 0xBC),
    (".", "period", 0xBE),
    ("/", "slash", 0xBF),
    ("\\", "backslash", 0xDC),
    ("space", "space", 0x20),
    ("tab", "Tab", 0x09),
    ("enter", "Return", 0x0D),
    ("escape", "Escape", 0x1B),
    ("backspace", "BackSpace", 0x08),
    ("delete", "Delete", 0x2E),
    ("insert", "Insert", 0x2D),
    ("home", "Home", 0x24),
    ("end", "End", 0x23),
    ("pageup", "Prior", 0x21),
    ("pagedown", "Next", 0x22),
    ("left", "Left", 0x25),
    ("up", "Up", 0x26),
    ("right", "Right", 0x27),
    ("down", "Down", 0x28),
];

/// A function key's number: "f5" is 5.
fn function_key(key: &str) -> Option<u16> {
    key.strip_prefix('f').and_then(|n| n.parse().ok()).filter(|n| (1..=24).contains(n))
}

/// The key's X keysym name: also the portal's name for it.
#[cfg_attr(windows, allow(dead_code))]
fn keysym_name(key: &str) -> Option<String> {
    if let Some(n) = function_key(key) {
        return Some(format!("F{n}"));
    }
    if key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some(key.to_owned());
    }
    NAMED.iter().find(|(name, _, _)| *name == key).map(|(_, sym, _)| (*sym).to_owned())
}

#[cfg(target_os = "linux")]
fn start() {
    if crate::call_screen::portal_only() {
        crate::io::spawn(async {
            if let Err(err) = portal::run().await {
                eprintln!("flaq: push to talk in the background: {err}");
                RUNNING.store(false, Ordering::Relaxed);
            }
        });
    } else {
        std::thread::spawn(x11::run);
    }
}

#[cfg(windows)]
fn start() {
    std::thread::spawn(win::run);
}

/// Reads the key's state every 15 ms until push to talk isn't wanted.
fn poll(mut down: impl FnMut(&Combo) -> bool) {
    let mut combo: Option<(String, Combo)> = None;
    while let Some(key) = wanted_or_stop() {
        if combo.as_ref().is_none_or(|(k, _)| *k != key) {
            combo = Some((key.clone(), parse(&key)));
        }
        if let Some((_, c)) = &combo {
            HELD.store(down(c), Ordering::Relaxed);
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(target_os = "linux")]
mod x11 {
    use std::ffi::CString;

    use x11_dl::xlib::Xlib;

    use super::{Combo, keysym_name, poll};

    pub fn run() {
        let Ok(xlib) = Xlib::open() else { return super::stop() };
        // SAFETY: a connection of this thread's own, closed below.
        let display = unsafe { (xlib.XOpenDisplay)(std::ptr::null()) };
        if display.is_null() {
            return super::stop();
        }
        let code = |name: &str| -> u8 {
            let Ok(name) = CString::new(name) else { return 0 };
            // SAFETY: the display is open; a name X doesn't know gives 0.
            unsafe { (xlib.XKeysymToKeycode)(display, (xlib.XStringToKeysym)(name.as_ptr())) }
        };
        let either = |left: &str, right: &str| [code(left), code(right)];
        let mods = [
            ("ctrl", either("Control_L", "Control_R")),
            ("alt", either("Alt_L", "Alt_R")),
            ("shift", either("Shift_L", "Shift_R")),
            ("super", either("Super_L", "Super_R")),
        ];
        poll(|c: &Combo| {
            let mut keys = [0 as std::ffi::c_char; 32];
            // SAFETY: XQueryKeymap fills the 32 bytes it is given.
            unsafe { (xlib.XQueryKeymap)(display, keys.as_mut_ptr()) };
            let is_down = |k: u8| k != 0 && keys[k as usize / 8] as u8 & (1 << (k % 8)) != 0;
            let key = keysym_name(&c.key).map_or(0, |name| code(&name));
            let mods_down = c.mods.iter().all(|m| mods.iter().any(|(n, ks)| n == m && ks.iter().any(|k| is_down(*k))));
            is_down(key) && mods_down
        });
        // SAFETY: opened above, used by nothing else.
        unsafe { (xlib.XCloseDisplay)(display) };
    }
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

    use super::{Combo, NAMED, function_key, poll};

    fn code(key: &str) -> Option<u16> {
        if let Some(n) = function_key(key) {
            return Some(0x6F + n);
        }
        if key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Some(key.to_ascii_uppercase().as_bytes()[0] as u16);
        }
        NAMED.iter().find(|(name, _, _)| *name == key).map(|(_, _, vk)| *vk)
    }

    fn down(vk: u16) -> bool {
        // SAFETY: reads the key's state; any code is allowed.
        unsafe { GetAsyncKeyState(vk as i32) < 0 }
    }

    pub fn run() {
        poll(|c: &Combo| {
            let mods = c.mods.iter().all(|m| match *m {
                "ctrl" => down(0x11),
                "alt" => down(0x12),
                "shift" => down(0x10),
                _ => down(0x5B) || down(0x5C),
            });
            code(&c.key).is_some_and(down) && mods
        });
    }
}

/// The watcher couldn't start: push to talk stays in the window.
#[cfg_attr(windows, allow(dead_code))]
fn stop() {
    RUNNING.store(false, Ordering::Relaxed);
}

#[cfg(target_os = "linux")]
mod portal {
    use std::sync::atomic::Ordering;

    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use futures_util::StreamExt;

    use super::{HELD, WANTED, keysym_name, parse};

    const ID: &str = "push-to-talk";

    /// The portal's name for a keybind: "CTRL+SHIFT+grave".
    fn trigger(combo: &str) -> Option<String> {
        let c = parse(combo);
        let mods = c.mods.iter().map(|m| match *m {
            "ctrl" => "CTRL",
            "alt" => "ALT",
            "shift" => "SHIFT",
            _ => "LOGO",
        });
        let key = keysym_name(&c.key)?;
        Some(mods.chain([key.as_str()]).collect::<Vec<_>>().join("+"))
    }

    /// Binds the shortcut once and follows it for as long as the app runs;
    /// it counts only while push to talk is wanted.
    pub async fn run() -> ashpd::Result<()> {
        let key = WANTED.lock().unwrap().clone().unwrap_or_default();
        let proxy = GlobalShortcuts::new().await?;
        let session = proxy.create_session(Default::default()).await?;
        let preferred = trigger(&key);
        let shortcut = NewShortcut::new(ID, tr!("Push to Talk")).preferred_trigger(preferred.as_deref());
        proxy.bind_shortcuts(&session, &[shortcut], None, Default::default()).await?.response()?;
        let pressed = proxy.receive_activated().await?.filter(|a| std::future::ready(a.shortcut_id() == ID));
        let released = proxy.receive_deactivated().await?.filter(|d| std::future::ready(d.shortcut_id() == ID));
        let mut events = futures_util::stream::select(pressed.map(|_| true), released.map(|_| false));
        while let Some(down) = events.next().await {
            let wanted = WANTED.lock().unwrap().is_some();
            HELD.store(down && wanted, Ordering::Relaxed);
        }
        drop(session);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keybinds_parse() {
        let c = parse("ctrl-shift-`");
        assert_eq!((c.mods, c.key.as_str()), (vec!["ctrl", "shift"], "`"));
        assert_eq!(parse("alt--").key, "-");
        assert_eq!(parse("f13").key, "f13");
        assert_eq!(keysym_name("f13").as_deref(), Some("F13"));
        assert_eq!(keysym_name("`").as_deref(), Some("grave"));
        assert_eq!(keysym_name("q").as_deref(), Some("q"));
    }
}
