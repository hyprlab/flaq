//! Updating on Windows (updates.rs), through WinSparkle (winsparkle.org).
//! Its DLL sits beside flaq.exe, put there by the installer
//! (packaging/windows). The app reads flaq.dev's feed itself, to say when
//! there's a newer Flaq (a beta reads the beta feed, which carries the
//! stable releases too); WinSparkle's own daily look is off, so it says so
//! only once. Asked to update, WinSparkle downloads the installer, checks it
//! against flaq.dev's key, and has the app quit so the installer can run;
//! the installer opens the app again (flaq.wxs). A build run from cargo has
//! no DLL beside it and sends you to flaq.dev instead.

use std::ffi::{CString, c_char, c_int};
use std::sync::OnceLock;

use gpui_kit::App;
use libloading::Library;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::updates::{Found, beta, fetch, from_appcast};

/// flaq.dev's update key (Flatout's Repository > Signing): only installers
/// it signed are run. It never changes without every Windows install being
/// told by an update signed with the old one.
const KEY: &str = "8B+5nlLt8vnK8HollV4nHbg2rDKLm4GTLPYYPtOf2n4=";

fn feed() -> &'static str {
    if beta() { "https://flaq.dev/winsparkle/appcast-beta.xml" } else { "https://flaq.dev/winsparkle/appcast.xml" }
}

/// The newest version the app's feed offers.
pub async fn latest() -> Result<Option<Found>, String> {
    let xml = fetch(feed()).await?.unwrap_or_default();
    Ok(from_appcast(&String::from_utf8_lossy(&xml)).map(|version| Found { version, file: None }))
}

static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
/// Tells the app to quit, for an installer about to run.
static QUIT: OnceLock<UnboundedSender<()>> = OnceLock::new();

pub fn library() -> Option<&'static Library> {
    LIBRARY
        .get_or_init(|| {
            let dll = std::env::current_exe().ok()?.with_file_name("WinSparkle.dll");
            // SAFETY: WinSparkle's DLL from the installer, beside the app;
            // loading it runs nothing but its own initialization.
            unsafe { Library::new(dll) }.ok()
        })
        .as_ref()
}

/// Calls one of WinSparkle's functions, typed as its header declares it
/// (`__cdecl` is the C convention on x64 and ARM64).
fn call<F: Copy>(name: &str, with: impl FnOnce(F)) {
    let Some(library) = library() else { return };
    // SAFETY: each caller names a function of winsparkle.h with its type.
    if let Ok(f) = unsafe { library.get::<F>(name.as_bytes()) } {
        with(*f);
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

extern "C" fn can_shut_down() -> c_int {
    1
}

extern "C" fn shut_down() {
    if let Some(quit) = QUIT.get() {
        let _ = quit.send(());
    }
}

pub fn start(cx: &mut App) {
    if library().is_none() {
        return;
    }
    let (quit, mut asked) = unbounded_channel();
    let _ = QUIT.set(quit);
    cx.spawn(async move |cx| {
        if asked.recv().await.is_some() {
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
    let feed = CString::new(feed()).expect("no zero in the address");
    let key = CString::new(KEY).expect("no zero in the key");
    let place = CString::new("Software\\Hyprlab\\Flaq\\WinSparkle").expect("no zero in the path");
    let language = CString::new(flaq_i18n::system_language().replace('_', "-")).unwrap_or_default();
    let (company, app, version) = (wide("Hyprlab"), wide("Flaq"), wide(env!("CARGO_PKG_VERSION")));
    type Text = unsafe extern "C" fn(*const c_char);
    // SAFETY: the strings outlive the calls, and WinSparkle copies them.
    unsafe {
        call::<Text>("win_sparkle_set_appcast_url", |f| f(feed.as_ptr()));
        call::<unsafe extern "C" fn(*const c_char) -> c_int>("win_sparkle_set_eddsa_public_key", |f| {
            f(key.as_ptr());
        });
        call::<unsafe extern "C" fn(*const u16, *const u16, *const u16)>("win_sparkle_set_app_details", |f| {
            f(company.as_ptr(), app.as_ptr(), version.as_ptr());
        });
        call::<Text>("win_sparkle_set_registry_path", |f| f(place.as_ptr()));
        call::<Text>("win_sparkle_set_lang", |f| f(language.as_ptr()));
        // The app looks itself (updates.rs), and says so in its own way.
        call::<unsafe extern "C" fn(c_int)>("win_sparkle_set_automatic_check_for_updates", |f| f(0));
        call::<unsafe extern "C" fn(extern "C" fn() -> c_int)>("win_sparkle_set_can_shutdown_callback", |f| {
            f(can_shut_down);
        });
        call::<unsafe extern "C" fn(extern "C" fn())>("win_sparkle_set_shutdown_request_callback", |f| {
            f(shut_down);
        });
        call::<unsafe extern "C" fn()>("win_sparkle_init", |f| f());
    }
    cx.on_app_quit(|_| async {
        // SAFETY: WinSparkle's cleanup, once, as the app quits.
        call::<unsafe extern "C" fn()>("win_sparkle_cleanup", |f| unsafe { f() });
    })
    .detach();
}

/// Downloads and installs the newest version, showing WinSparkle's progress.
pub fn install() {
    // SAFETY: a function of winsparkle.h, after win_sparkle_init.
    call::<unsafe extern "C" fn()>("win_sparkle_check_update_with_ui_and_install", |f| unsafe { f() });
}
