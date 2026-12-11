//! What moves in the workspace on its own clock (motion.rs), rather than
//! GPUI's: a popover fading out after it closes and the member list sliding
//! shut. While one moves each frame asks for the next, and what has
//! finished leaving goes.

use gpui_kit::Window;

use crate::motion::{LEAVE, SMOOTH};
use crate::workspace::Workspace;

impl Workspace {
    /// Called from each render.
    pub fn keep_moving(&mut self, window: &mut Window) {
        if self.popover_leaving.as_ref().is_some_and(|l| l.gone(LEAVE)) {
            self.popover_leaving = None;
        }
        if self.member_leaving.as_ref().is_some_and(|l| l.gone(SMOOTH)) {
            self.member_leaving = None;
        }
        if self.popover_leaving.is_some() || self.member_leaving.is_some() {
            window.request_animation_frame();
        }
    }
}
