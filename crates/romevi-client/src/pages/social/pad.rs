// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pad in the overlay: the left stick moves the cursor, the right one scrolls, A clicks and B
//! goes back. The runtime gives the pad after the rest of its poll (`romevi_input_v1`); an older
//! one gives none.

use std::time::Duration;

use crate::pages::host::{LEFT_BUTTON, NOTCH_PIXELS, Pad};

/// The runtime's bits of A and B.
const A: u32 = 0x4;
const B: u32 = 0x8;
/// ... and of its cross, left and right.
const CROSS_LEFT: u32 = 0x100;
const CROSS_RIGHT: u32 = 0x200;
/// Virtual keys: Escape (what B does in the overlay), Enter, left and right.
const ESCAPE: u32 = 0x1b;
const ENTER: u32 = 0x0d;
const LEFT: u32 = 0x25;
const RIGHT: u32 = 0x27;
/// A stick nearer its middle than this rests.
const REST: f32 = 0.2;
/// How far a stick held all the way moves the cursor in a second, as a share of the frame's
/// height.
const CURSOR_SPEED: f32 = 1.2;
/// How many wheel notches a stick held all the way scrolls in a second.
const SCROLL_SPEED: f32 = 12.0;
/// The longest time between two polls that counts: after a pause the cursor does not leap.
const LONGEST_STEP: Duration = Duration::from_millis(50);

/// A stick's place past its rest, slow near the middle.
fn eased(x: f32, y: f32) -> (f32, f32) {
    let length = x.hypot(y);
    if !length.is_finite() || length <= REST {
        return (0.0, 0.0);
    }
    let past = ((length - REST) / (1.0 - REST)).min(1.0);
    (x / length * past * past, y / length * past * past)
}

impl Pad {
    /// The keys and buttons its buttons stand for in the overlay.
    pub(super) fn pressed(&self) -> impl Iterator<Item = u32> + use<> {
        let buttons = self.buttons;
        [(A, LEFT_BUTTON), (B, ESCAPE)]
            .into_iter()
            .filter(move |(button, _)| buttons & button != 0)
            .map(|(_, code)| code)
    }

    /// The keys its buttons stand for while the overlay's page is not there: A presses the chosen
    /// button, and the cross chooses another.
    pub(super) fn chooses(&self) -> impl Iterator<Item = u32> + use<> {
        let buttons = self.buttons;
        [
            (A, ENTER),
            (B, ESCAPE),
            (CROSS_LEFT, LEFT),
            (CROSS_RIGHT, RIGHT),
        ]
        .into_iter()
        .filter(move |(button, _)| buttons & button != 0)
        .map(|(_, code)| code)
    }

    /// Whether anything on it is pressed or off its rest.
    pub(super) fn touched(&self) -> bool {
        self.buttons != 0
            || eased(self.left_x, self.left_y) != (0.0, 0.0)
            || eased(self.right_x, self.right_y) != (0.0, 0.0)
    }

    /// Whether all of `buttons` are held; never for none.
    pub(super) fn holds(&self, buttons: u32) -> bool {
        buttons != 0 && self.buttons & buttons == buttons
    }

    /// How far the left stick moves the cursor in `step` on a frame `height` tall, in pixels.
    pub(in crate::pages) fn moves(&self, step: Duration, height: u32) -> (f32, f32) {
        let (x, y) = eased(self.left_x, self.left_y);
        let far = CURSOR_SPEED * height as f32 * step.min(LONGEST_STEP).as_secs_f32();
        (x * far, -y * far)
    }

    /// How far the right stick scrolls in `step`, in a page's pixels.
    pub(super) fn scrolls(&self, step: Duration) -> f32 {
        let (_, y) = eased(self.right_x, self.right_y);
        y * SCROLL_SPEED * NOTCH_PIXELS * step.min(LONGEST_STEP).as_secs_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: Duration = Duration::from_millis(8);

    #[test]
    fn a_click_and_b_goes_back_and_other_buttons_are_nothing() {
        let pad = |buttons| Pad {
            buttons,
            ..Pad::default()
        };
        assert_eq!(pad(A).pressed().collect::<Vec<_>>(), [LEFT_BUTTON]);
        assert_eq!(pad(A | B).pressed().count(), 2);
        assert_eq!(pad(!(A | B)).pressed().count(), 0);
        assert!(pad(0x3000).holds(0x3000) && !pad(0x1000).holds(0x3000));
        assert!(!pad(0).holds(0), "no buttons bound: never held");
    }

    #[test]
    fn a_stick_moves_the_cursor_its_way_and_rests_in_the_middle() {
        let left = |x, y| Pad {
            left_x: x,
            left_y: y,
            ..Pad::default()
        };
        assert_eq!(left(0.1, -0.1).moves(STEP, 1080), (0.0, 0.0));
        assert!(!left(0.1, -0.1).touched() && left(0.0, 1.0).touched());
        let (x, y) = left(0.0, 1.0).moves(STEP, 1080);
        assert!(x == 0.0 && y < 0.0, "up on the stick is up on the screen");
        let slow = left(0.5, 0.0).moves(STEP, 1080).0;
        let fast = left(1.0, 0.0).moves(STEP, 1080).0;
        assert!(slow > 0.0 && slow < fast / 2.0);
        // After a pause: no leap.
        let late = left(1.0, 0.0).moves(Duration::from_secs(3), 1080).0;
        assert!(late < 1080.0 / 10.0);
        assert_eq!(left(f32::NAN, 0.0).moves(STEP, 1080), (0.0, 0.0));
        let right = Pad {
            right_y: 1.0,
            ..Pad::default()
        };
        assert!(right.scrolls(STEP) > 0.0 && left(1.0, 1.0).scrolls(STEP) == 0.0);
    }
}
