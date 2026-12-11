//! How things move, the same way everywhere: what arrives fades in and
//! settles into place, what leaves fades out, and what changes shape under
//! the pointer eases into it instead of snapping. Reduced motion (App
//! settings) holds all of it still: GPUI's own animations through
//! `App::set_reduce_motion` (prefs.rs), the timed ones here through
//! `progress`.

use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationElement, AnimationExt, Div, ElementId, IntoElement, SpringAnimation, SpringAnimationElement,
    SpringConfig, Styled, div,
};

use crate::zoom::px;

/// A menu, a bubble, a toolbar: quick, so it never feels in the way.
pub const QUICK: Duration = Duration::from_millis(150);
/// A panel, a sheet, a page: long enough to be seen.
pub const SMOOTH: Duration = Duration::from_millis(240);
/// How long something takes to fade out.
pub const LEAVE: Duration = Duration::from_millis(120);

/// Fast at first, gently at the end (a cubic ease-out).
pub fn ease_out(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

/// How far along a move begun at `since` and lasting `length` is, eased;
/// always the end under reduced motion.
pub fn progress(since: Instant, length: Duration) -> f32 {
    if crate::prefs::reduced_motion() {
        return 1.;
    }
    ease_out(since.elapsed().as_secs_f32() / length.as_secs_f32())
}

/// An element arriving: it fades in while it slides `rise` pixels up into
/// place (down, when `rise` is negative), taking the same room throughout.
/// It plays once each time the element appears under `id`. It moves by the
/// element's top and bottom margins: one with margins of its own goes in a
/// `div` first.
pub fn arrive<E: Styled + IntoElement + 'static>(
    el: E,
    id: impl Into<ElementId>,
    rise: f32,
    length: Duration,
) -> AnimationElement<E> {
    el.with_animation(id, Animation::new(length).with_easing(ease_out), move |el, t| {
        let off = rise * (1. - t);
        el.opacity(t).mt(px(off)).mb(px(-off))
    })
}

/// An element fading in where it stands.
pub fn fade_in<E: Styled + IntoElement + 'static>(
    el: E,
    id: impl Into<ElementId>,
    length: Duration,
) -> AnimationElement<E> {
    el.with_animation(id, Animation::new(length).with_easing(ease_out), |el, t| el.opacity(t))
}

/// A panel sliding open from the side it is on: its width grows from none
/// to `width` while what is in it, drawn at its full width, is uncovered.
pub fn slide_open(panel: Div, id: impl Into<ElementId>, width: f32) -> AnimationElement<Div> {
    div().flex().flex_none().h_full().overflow_hidden().child(panel).with_animation(
        id,
        Animation::new(SMOOTH).with_easing(ease_out),
        move |el, t| el.w(px(width * t)),
    )
}

/// A soft spring for the pointer: settles in about a fifth of a second
/// with no bounce.
fn soft() -> SpringConfig {
    SpringConfig::new(420., 41., 1.)
}

/// `el` drawn by `draw` at a value that eases toward `to` whenever it
/// changes (a corner's radius, a bar's height). `id` keeps its place
/// between frames; it starts at `to` the first time.
pub fn ease_to(
    el: Div,
    id: impl Into<ElementId>,
    to: f32,
    draw: impl FnOnce(Div, f32) -> Div + 'static,
) -> SpringAnimationElement<Div> {
    el.with_spring(id, SpringAnimation::new(soft()).to(to), draw)
}

/// Something that is leaving: kept a moment so it can fade out.
pub struct Leaving<T> {
    pub what: T,
    pub since: Instant,
}

impl<T> Leaving<T> {
    pub fn new(what: T) -> Self {
        Leaving { what, since: Instant::now() }
    }

    /// How much of it still shows, 1 down to 0.
    pub fn left(&self, length: Duration) -> f32 {
        1. - progress(self.since, length)
    }

    pub fn gone(&self, length: Duration) -> bool {
        crate::prefs::reduced_motion() || self.since.elapsed() >= length
    }
}

/// A cover over something leaving, so a click meant for what is under it
/// can't reach a menu that is only fading out.
pub fn inert() -> Div {
    div().absolute().inset_0().occlude()
}

#[cfg(test)]
mod tests {
    use super::ease_out;

    #[test]
    fn easing_starts_fast_and_ends_at_rest() {
        assert_eq!(ease_out(0.), 0.);
        assert_eq!(ease_out(1.), 1.);
        assert_eq!(ease_out(2.), 1.);
        assert!(ease_out(0.5) > 0.8);
    }
}
