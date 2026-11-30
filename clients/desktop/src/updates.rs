//! Updates on Windows, through WinSparkle (winsparkle.org). Its DLL sits
//! beside flaq.exe, put there by the installer (packaging/windows). It reads
//! flaq.dev's feed (a beta reads the beta feed, which carries the stable
//! releases too), checks each update against flaq.dev's key, asks before
//! installing, and has the app quit so the new installer can run; that
//! installer opens the app again (flaq.wxs). A build run from cargo has no
//! DLL beside it and doesn't update. On Linux the AppImage updates itself
//! from flaq.dev, so nothing here runs there.

use gpui_kit::App;

/// flaq.dev's update key (Flatout's Repository > Signing): only installers
/// it signed are run. It never changes without every Windows install being
/// told by an update signed with the old one.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const KEY: &str = "8B+5nlLt8vnK8HollV4nHbg2rDKLm4GTLPYYPtOf2n4=";

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn feed() -> &'static str {
    if env!("CARGO_PKG_VERSION").contains('-') {
        "https://flaq.dev/winsparkle/appcast-beta.xml"
    } else {
        "https://flaq.dev/winsparkle/appcast.xml"
    }
}

/// Starts checking for updates in the background, once a day.
pub fn start(cx: &mut App) {
    #[cfg(target_os = "windows")]
    sparkle::start(cx);
    #[cfg(not(target_os = "windows"))]
    let _ = cx;
}

/// Whether this copy of the app updates itself here (and so offers to check).
pub fn available() -> bool {
    #[cfg(target_os = "windows")]
    return sparkle::library().is_some();
    #[cfg(not(target_os = "windows"))]
    false
}

/// Checks now, showing WinSparkle's own window with what it finds.
pub fn check_now() {
    #[cfg(target_os = "windows")]
    sparkle::check_now();
}

#[cfg(target_os = "windows")]
mod sparkle {
    use std::ffi::{CString, c_char, c_int};
    use std::sync::OnceLock;

    use gpui_kit::App;
    use libloading::Library;
    use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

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
        let feed = CString::new(super::feed()).expect("no zero in the address");
        let key = CString::new(super::KEY).expect("no zero in the key");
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
            call::<unsafe extern "C" fn(c_int)>("win_sparkle_set_automatic_check_for_updates", |f| f(1));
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

    pub fn check_now() {
        // SAFETY: a function of winsparkle.h, after win_sparkle_init.
        call::<unsafe extern "C" fn()>("win_sparkle_check_update_with_ui", |f| unsafe { f() });
    }
}
