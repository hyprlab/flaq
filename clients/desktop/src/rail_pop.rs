//! What shows beside a place on the rail, as Discord's: its name in a
//! bubble the moment the pointer is over it, and its menu on a right click
//! in place of the bubble, both pointing at it with the one arrow, drawn
//! from the same spot. Each fades in.

use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnchoredPositionMode, AnyElement, Context, Div, FontWeight, SharedString, Stateful, anchored, deferred,
    div, point, svg,
};

use crate::app::FlaqApp;
use crate::motion::{QUICK, fade_in};
use crate::palette::{Palette, palette};
use crate::zoom::px;

/// The rail's width inside its border, and the room between a place's face
/// and the arrow's tip.
const RAIL: f32 = 71.;
const GAP: f32 = 4.;
/// The arrow's outline; its fill lies 1.5 inside, and over the panel's
/// border, so the two read as one shape. It must meet the panel where its
/// edge is straight, short of the corners' curves: the bubble's straight
/// edge is about 22 high, and a menu's starts 16 below its top.
/// 9 wide, the panel's edge falls on a whole pixel at 100% and 200%.
const ARROW_W: f32 = 9.;
const ARROW_H: f32 = 18.;
/// The middle of a place, 48 high, where the arrow points.
const MIDDLE: f32 = 24.;
/// How far below a menu's top the arrow points: at its first item.
const MENU_ARROW: f32 = 26.;

fn arrow(p: &Palette) -> Div {
    let tip = |w: f32, h: f32, color| svg().path("icons/arrow-tip.svg").w(px(w)).h(px(h)).text_color(color);
    div()
        .relative()
        .w(px(ARROW_W))
        .h(px(ARROW_H))
        .child(tip(ARROW_W, ARROW_H, p.line_strong).absolute().left_0().top_0())
        .child(tip(ARROW_W - 1.5, ARROW_H - 3., p.surface).absolute().left(px(1.5)).top(px(1.5)))
        // The panel's border where the arrow joins it, covered however the
        // two round to the screen's pixels: from just inside the fill's
        // base, well into the panel.
        .child(div().absolute().left(px(ARROW_W - 1.5)).top(px(3.)).w(px(3.)).h(px(ARROW_H - 6.)).bg(p.surface))
}

/// `el` over the app with its `anchor` at (x, y) from the place's corner.
fn place(el: impl IntoElement, anchor: Anchor, x: f32, y: f32, priority: usize, snap: bool) -> AnyElement {
    let at = anchored().position_mode(AnchoredPositionMode::Local).anchor(anchor).position(point(px(x), px(y)));
    let at = if snap { at.snap_to_window_with_margin(px(8.)) } else { at };
    deferred(at.child(el)).with_priority(priority).into_any_element()
}

fn bubble(p: &Palette, text: String) -> Div {
    div()
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(p.surface)
        .border_1()
        .border_color(p.line_strong)
        .shadow_lg()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.ink)
        .whitespace_nowrap()
        .child(text)
}

/// Where a face `face` wide, centered on the rail, ends: from the left edge
/// of its place, which sits `inset` in from the rail's (in a folder).
pub fn reach(inset: f32, face: f32) -> f32 {
    RAIL / 2. - inset + face / 2.
}

impl FlaqApp {
    /// Whether the pointer is over the place on the rail named `id`.
    pub fn rail_lit(&self, id: &str) -> bool {
        self.rail_hover.as_deref() == Some(id)
    }

    /// `slot`, a place on the rail whose face ends `reach` from its left
    /// edge, with its name beside it while the pointer is over it, or
    /// `menu` while open.
    pub fn rail_pop(
        &self,
        slot: Stateful<Div>,
        id: SharedString,
        name: String,
        reach: f32,
        menu: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = palette(cx);
        // What's anchored lands on whole pixels, and a face on the rail ends
        // half way through one: the tip goes to the face's side of it.
        let tip = (reach + GAP).floor();
        let edge = tip + ARROW_W - 1.;
        let menus = self.rail_menu.is_some() || self.folder_menu.is_some();
        let panel = match menu {
            Some(menu) => {
                let menu = fade_in(menu.occlude(), SharedString::from(format!("{id}-menu")), QUICK);
                Some(place(menu, Anchor::TopLeft, edge, MIDDLE - MENU_ARROW, 2, true))
            }
            None if !menus && self.rail_hover.as_ref() == Some(&id) => {
                let bubble = fade_in(bubble(&p, name), SharedString::from(format!("{id}-bubble")), QUICK);
                Some(place(bubble, Anchor::LeftCenter, edge, MIDDLE, 2, false))
            }
            None => None,
        };
        let shown = panel.map(|panel| {
            div().absolute().top_0().left_0().child(panel).child(place(
                fade_in(arrow(&p), SharedString::from(format!("{id}-arrow")), QUICK),
                Anchor::LeftCenter,
                tip,
                MIDDLE,
                3,
                false,
            ))
        });
        slot.on_hover(cx.listener(move |this, over: &bool, _, cx| {
            if *over {
                this.rail_hover = Some(id.clone());
            } else if this.rail_hover.as_ref() == Some(&id) {
                this.rail_hover = None;
            } else {
                return;
            }
            cx.notify();
        }))
        .children(shown)
    }
}
