// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Views nobody sees: a page drawn into the world that is out of sight, behind the camera or too
//! far away to be drawn is painted about once a second ([`UNSEEN_VIEW_FPS`]), and at its own rate
//! again as soon as the game says it is seen
//! ([`ViewSeen`](romevi_nui::ipc::ToHost::ViewSeen)). Its scripts, timers and sound run on as
//! before; only its pictures are fewer. A view with the player's hands on it is always seen.

use super::Views;

/// The most pictures a second of a view nobody sees: one, so that its picture is not far behind
/// when it comes into sight, and the next picture is made at once then.
const UNSEEN_VIEW_FPS: u32 = 1;

/// The most pictures a second of a view of `fps` (its own rate), `seen` or not, `focused` (with
/// the player's hands on it) or not.
fn rate(fps: u32, seen: bool, focused: bool) -> u32 {
    if seen || focused {
        fps
    } else {
        UNSEEN_VIEW_FPS
    }
}

impl Views {
    /// [`ViewSeen`](romevi_nui::ipc::ToHost::ViewSeen): view `number` can be seen now, or not.
    /// One that waits for its resource's page keeps it for when it opens.
    pub(in super::super) fn seen(&mut self, number: u32, seen: bool) {
        if let Some(order) = self.waiting.get_mut(&number) {
            order.seen = seen;
        } else if let Some(view) = self.open.get_mut(&number) {
            view.seen = seen;
            self.pace(number);
        }
    }

    /// How often view `number` is painted from now on, as it is seen and has the hands or not.
    pub(super) fn pace(&self, number: u32) {
        if let Some(view) = self.open.get(&number) {
            let focused = self.focused.is_some_and(|(focused, _)| focused == number);
            view.frames.limit(rate(view.fps, view.seen, focused));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_nobody_sees_is_painted_once_a_second_unless_it_has_the_hands() {
        assert_eq!(rate(30, true, false), 30);
        assert_eq!(rate(30, false, false), UNSEEN_VIEW_FPS);
        assert_eq!(rate(30, false, true), 30);
    }
}
