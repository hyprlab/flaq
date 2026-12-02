//! The window's frame, drawn by the app the way GNOME's own apps draw theirs
//! (libadwaita): round corners, square only when the window fills the
//! screen; a bar along the top that moves the window; and round buttons for
//! minimize, maximize and close at the ends the desktop asks for. The
//! corners stay the same on every desktop the app is built for. On Windows
//! the system draws the corners (round, square when maximized) and works
//! the round buttons itself, as its own caption buttons.

use std::cell::Cell;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Decorations, Div, Hsla, MAX_BUTTONS_PER_SIDE, MouseButton, MouseMoveEvent, Pixels, Stateful,
    StyleRefinement, Window, WindowButton, WindowButtonLayout, WindowControlArea, div,
};

use crate::palette::palette;
use crate::ui::icon;
use crate::zoom::px;

/// GNOME's window corner radius.
pub const RADIUS: f32 = 12.;

fn drawn_by_app(window: &Window) -> bool {
    matches!(window.window_decorations(), Decorations::Client { .. })
}

/// Whether the app draws the window controls: on Windows, where the window
/// has no title bar of the system's, and wherever it draws the frame.
fn draws_controls(window: &Window) -> bool {
    cfg!(target_os = "windows") || (cfg!(not(target_os = "macos")) && drawn_by_app(window))
}

/// The window's corner radius right now: square only when it is maximized
/// or fullscreen, or when the desktop draws the frame instead.
pub fn radius(window: &Window) -> Pixels {
    if drawn_by_app(window) && !window.is_maximized() && !window.is_fullscreen() { px(RADIUS) } else { px(0.) }
}

/// The radius of what lies inside the frame's one-pixel outline.
pub fn inner_radius(window: &Window) -> Pixels {
    let r = radius(window);
    if r > px(1.) { r - px(1.) } else { px(0.) }
}

thread_local! {
    /// A press on a drag region that hasn't moved yet.
    static PRESSED: Cell<bool> = const { Cell::new(false) };
}

/// A region that moves the window once a press on it moves and maximizes
/// it on a double click. Controls in it keep their own presses with
/// `owns_press`. On Windows the system moves the window, so it does all
/// this itself. A right click on it is nobody's: the window menu is the
/// title bar's alone (`WindowBar`), so it is kept from the system's too.
pub fn drag_region(el: Div) -> Div {
    mover(el)
        .on_mouse_down(MouseButton::Right, |_, _, cx: &mut App| cx.stop_propagation())
        .on_mouse_up(MouseButton::Right, |_, _, cx: &mut App| cx.stop_propagation())
}

fn mover(el: Div) -> Div {
    let el = if cfg!(target_os = "windows") { el.window_control_area(WindowControlArea::Drag) } else { el };
    el.on_mouse_down(MouseButton::Left, |ev, window: &mut Window, _| {
        if window.default_prevented() {
            return;
        }
        PRESSED.set(ev.click_count < 2);
        if ev.click_count >= 2 {
            window.zoom_window();
        }
    })
    .on_mouse_move(|ev: &MouseMoveEvent, window: &mut Window, _| {
        if ev.pressed_button == Some(MouseButton::Left) && PRESSED.replace(false) {
            window.start_window_move();
        }
    })
    .on_mouse_up(MouseButton::Left, |_, _, _| PRESSED.set(false))
}

/// The title bar: it moves the window, and a right click on it opens the
/// window menu, which Windows opens itself.
fn title_region(el: Div) -> Div {
    mover(el).on_mouse_down(MouseButton::Right, |ev, window: &mut Window, _| {
        if !window.default_prevented() && drawn_by_app(window) {
            window.show_window_menu(ev.position);
        }
    })
}

/// A press on a control inside a drag region is the control's, not a drag,
/// and a right click on it is its own too, not the window menu's.
/// On Windows the control also hides the region under it from the system.
pub fn owns_press(el: Stateful<Div>) -> Stateful<Div> {
    let el = if cfg!(target_os = "windows") { el.occlude() } else { el };
    el.on_mouse_down(MouseButton::Left, |_, window: &mut Window, _| window.prevent_default())
        .on_mouse_down(MouseButton::Right, |_, window: &mut Window, _| window.prevent_default())
}

/// A bar along the top of the window, its title bar: it moves the window,
/// opens the window menu on a right click, and holds the window controls where GNOME's button layout puts them. Where two bars sit
/// side by side (a conversation and its thread), each holds one end's.
#[derive(IntoElement)]
pub struct WindowBar {
    style: StyleRefinement,
    children: Vec<AnyElement>,
    left: bool,
    right: bool,
}

impl WindowBar {
    pub fn new() -> Self {
        Self { style: StyleRefinement::default(), children: Vec::new(), left: true, right: true }
    }

    /// Which ends draw their controls: the left end's, the right end's.
    pub fn ends(mut self, left: bool, right: bool) -> Self {
        (self.left, self.right) = (left, right);
        self
    }
}

impl Styled for WindowBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for WindowBar {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for WindowBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let layout = cx.button_layout().unwrap_or(WindowButtonLayout {
            left: [None; MAX_BUTTONS_PER_SIDE],
            right: [Some(WindowButton::Minimize), Some(WindowButton::Maximize), Some(WindowButton::Close)],
        });
        let mut bar = div();
        *bar.style() = self.style;
        title_region(bar.flex().items_center())
            .children(self.left.then(|| controls(layout.left, window, cx)).flatten())
            .child(div().flex().flex_1().min_w_0().h_full().items_center().children(self.children))
            .children(self.right.then(|| controls(layout.right, window, cx)).flatten())
    }
}

/// One end's window controls. On macOS the system draws its own.
fn controls(buttons: [Option<WindowButton>; MAX_BUTTONS_PER_SIDE], window: &Window, cx: &App) -> Option<Div> {
    if !draws_controls(window) {
        return None;
    }
    let supported = window.window_controls();
    let (ink, maximized) = (palette(cx).ink, window.is_maximized());
    let shown: Vec<_> = buttons
        .into_iter()
        .flatten()
        .filter(|b| match b {
            WindowButton::Minimize => supported.minimize,
            WindowButton::Maximize => supported.maximize,
            WindowButton::Close => true,
        })
        .map(|b| control(b, maximized, ink))
        .collect();
    (!shown.is_empty()).then(|| div().flex().flex_none().items_center().gap(px(3.)).children(shown))
}

/// One round button as libadwaita draws it: a 24px disc of the text color
/// at 10%, 15% under the pointer and 30% pressed, in a 34px target. On
/// Windows the system works it through the hit test, as its own caption
/// buttons (snap layouts on maximize included), and its click never arrives.
fn control(button: WindowButton, maximized: bool, ink: Hsla) -> Stateful<Div> {
    let (glyph, area) = match button {
        WindowButton::Minimize => ("window-minimize", WindowControlArea::Min),
        WindowButton::Maximize if maximized => ("window-restore", WindowControlArea::Max),
        WindowButton::Maximize => ("window-maximize", WindowControlArea::Max),
        WindowButton::Close => ("window-close", WindowControlArea::Close),
    };
    let disc = div()
        .id("disc")
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(ink.opacity(0.1))
        .group_hover(glyph, |s| s.bg(ink.opacity(0.15)))
        .group_active(glyph, |s| s.bg(ink.opacity(0.3)))
        .child(icon(glyph, 16., ink));
    let target = owns_press(div().id(glyph));
    let target = if cfg!(target_os = "windows") { target.window_control_area(area) } else { target };
    target
        .group(glyph)
        .size(px(34.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .on_click(move |_, window, cx| match button {
            WindowButton::Minimize => window.minimize_window(),
            WindowButton::Maximize => window.zoom_window(),
            // With "Minimize instead of closing", notifications keep coming.
            WindowButton::Close if crate::prefs::prefs(cx).keep_running => window.minimize_window(),
            WindowButton::Close => window.remove_window(),
        })
        .child(disc)
}
