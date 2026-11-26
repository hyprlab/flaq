//! Flaq for the desktop: the web client's interface drawn natively with
//! GPUI, on the same API and end-to-end encryption (docs/API.md,
//! docs/ENCRYPTION.md).

mod app;
mod assets;
mod composer;
mod io;
mod live;
mod messages;
mod palette;
mod pane;
mod rich;
mod sidebar;
mod sign_in;
mod time;
mod timeline;
mod ui;
mod workspace;

use gpui_kit::{AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

fn main() {
    gpui_kit::application().with_assets(assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        assets::load_fonts(cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions { title: Some("Flaq".into()), ..Default::default() }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1280.), px(800.)), cx))),
            window_min_size: Some(size(px(720.), px(480.))),
            app_id: Some("org.hyprlab.Flaq".into()),
            ..Default::default()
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
