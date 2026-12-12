//! Flaq for the desktop, drawn natively with GPUI, on the same API and end-to-end encryption (docs/API.md,
//! docs/ENCRYPTION.md).

// A window app on Windows, with no console window beside it.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[macro_use]
extern crate flaq_i18n;

/// The catalog the app's text is in (docs/TRANSLATING.md).
const I18N_DOMAIN: &str = "desktop";

mod about;
mod animated;
mod app;
mod app_connects;
mod app_prefs;
mod app_settings;
#[cfg(target_os = "linux")]
mod appimage;
mod assets;
mod audio;
mod audio_ui;
mod autocomplete;
mod av1;
mod bots_ui;
mod call;
mod call_audio;
mod call_camera;
mod call_panel;
mod call_screen;
mod call_stream;
mod call_video;
mod call_view;
mod camera_background;
mod camera_pictures;
mod categories;
mod category_menu;
mod channel_perms;
mod channel_settings;
mod channel_voice;
mod chrome;
mod community_ui;
mod composer;
mod composer_files;
mod composer_suggest;
mod conversation_menu;
mod convert;
#[cfg(target_os = "linux")]
mod convert_gst;
#[cfg(target_os = "windows")]
mod convert_mf;
mod dialog;
mod embeds_ui;
mod emoji;
mod emoji_picker;
mod events_ui;
mod forum;
mod forward_ui;
mod friends_ui;
mod gif_picker;
mod go_live;
mod h264;
mod highlight;
mod history;
mod home_page;
mod home_sync;
mod home_view;
mod inbox;
mod io;
mod kem_prompt;
mod keybinds;
mod links;
mod lists_view;
mod live;
mod me_menu;
mod media_facts;
mod member_list;
mod members;
mod message_dialogs;
mod message_files;
mod messages;
mod moderation_ui;
mod motion;
mod msgbar;
mod new_channel;
mod new_dm;
mod notifications;
mod notify_menus;
mod palette;
mod pane;
mod perms;
mod pictures;
mod polls_ui;
mod popover;
mod prefs;
mod presence;
mod profile;
mod ptt_global;
mod rail_folders;
mod rail_menu;
mod rail_pop;
mod reactions;
mod recorder;
mod replies;
mod rich;
mod ring_ui;
mod search_view;
mod security_dialog;
mod servers;
mod settings;
mod settings_accounts;
mod settings_admin;
mod settings_admin_people;
mod settings_community;
mod settings_frame;
mod settings_integrations;
mod settings_modal;
mod settings_moderation;
mod settings_onboarding;
mod settings_pictures;
mod settings_privacy;
mod settings_profile;
mod settings_roles;
mod settings_server;
mod settings_soundboard;
mod settings_view;
mod sidebar;
mod sign_in;
mod sign_in_view;
mod soundboard;
mod sounds;
mod stage_view;
mod status_dialog;
mod sticker_picker;
mod stream_audio;
#[cfg(windows)]
mod stream_audio_windows;
mod switcher;
mod thread;
mod threads_ui;
mod time;
mod timeline;
mod tray;
mod typing;
mod ui;
mod update_feed;
mod update_get;
mod update_prompt;
mod update_ui;
mod updates;
#[cfg(target_os = "linux")]
mod updates_linux;
#[cfg(target_os = "windows")]
mod updates_windows;
mod video;
mod video_mp4;
mod video_settings;
mod video_ui;
mod video_webm;
mod viewer;
mod views;
mod voice_menu;
mod voice_settings;
mod voice_ui;
mod welcome;
mod workspace;
mod workspace_motion;
mod zoom;

use crate::zoom::px;
use gpui_kit::component::TitleBar;
use gpui_kit::{AppContext, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, size};

fn main() {
    // A copy already running takes the link, or just comes forward (links.rs).
    let link = links::from_args();
    if links::hand_over(link.as_deref()) {
        return;
    }
    // Its icon and links, for an AppImage, which no package installs.
    #[cfg(target_os = "linux")]
    appimage::integrate();
    flaq_core::api::set_user_agent(concat!("Flaq-Desktop/", env!("CARGO_PKG_VERSION")).into());
    // The computer's language, for the app's text and the servers' answers.
    flaq_i18n::set_language(&flaq_i18n::system_language());
    gpui_kit::application().with_assets(assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        // Windows' name for the app: the taskbar groups its windows by it,
        // and its toasts carry it (notifications.rs).
        cx.set_app_identity("org.hyprlab.Flaq", "Flaq");
        assets::load_fonts(cx);
        ptt_global::init(cx);
        camera_background::init(cx);
        // Before the window, which shows where updates stand.
        updates::start(cx);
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
            let app = cx.new(|cx| app::FlaqApp::new(window, cx));
            let later = links::listen();
            app.update(cx, |app, cx| app.follow_links(link, later, window, cx));
            app
        })
        .expect("the window opens");
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
