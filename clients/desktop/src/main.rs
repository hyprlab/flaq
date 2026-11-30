//! Flaq for the desktop, drawn natively with GPUI, on the same API and end-to-end encryption (docs/API.md,
//! docs/ENCRYPTION.md).

#[macro_use]
extern crate flaq_i18n;

/// The catalog the app's text is in (docs/TRANSLATING.md).
const I18N_DOMAIN: &str = "desktop";

mod app;
mod app_connects;
mod app_settings;
mod assets;
mod chrome;
mod composer;
mod composer_files;
mod dialog;
mod emoji;
mod emoji_picker;
mod home_sync;
mod home_view;
mod io;
mod lists_view;
mod live;
mod me_menu;
mod members;
mod message_dialogs;
mod message_files;
mod messages;
mod msgbar;
mod new_channel;
mod new_dm;
mod notifications;
mod palette;
mod pane;
mod reactions;
mod rich;
mod security_dialog;
mod servers;
mod settings;
mod settings_frame;
mod settings_view;
mod sidebar;
mod sign_in;
mod sign_in_view;
mod status_dialog;
mod thread;
mod time;
mod timeline;
mod ui;
mod views;
mod welcome;
mod workspace;

use gpui_kit::component::TitleBar;
use gpui_kit::{AppContext, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, px, size};

fn main() {
    flaq_core::api::set_user_agent(concat!("Flaq-Desktop/", env!("CARGO_PKG_VERSION")).into());
    // The computer's language, for the app's text and the servers' answers.
    flaq_i18n::set_language(&flaq_i18n::system_language());
    gpui_kit::application().with_assets(assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        assets::load_fonts(cx);
        // The app draws its own title bar and window controls (chrome.rs),
        // as GNOME and other Wayland desktops expect of an app.
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions { title: Some("Flaq".into()), ..TitleBar::title_bar_options() }),
            window_decorations: Some(WindowDecorations::Client),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1280.), px(800.)), cx))),
            window_min_size: Some(size(px(720.), px(480.))),
            app_id: Some("org.hyprlab.Flaq".into()),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            palette::apply(window, cx);
            window.observe_window_appearance(palette::apply).detach();
            cx.new(|cx| app::FlaqApp::new(window, cx))
        })
        .expect("the window opens");
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
