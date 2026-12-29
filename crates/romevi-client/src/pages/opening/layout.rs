// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where everything of the opening goes. The bar, its line, the mark and the friends column are the
//! page's own (romevi-client `src/social/bar.tsx`, `overlay.tsx`, `styles.css`), so the page fades in
//! over them without a jump. Lengths are the page's pixels: its picture's, stretched to the frame's
//! ([`Scale`]) and rounded, so every edge is sharp at any size.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use romevi_nui::social::frame::{self, Place};

use super::shape::{Colour, hex};
use crate::pages::notice::Panel;
use crate::pages::social::{Opening, State};

/// The page's colours (romevi-client `src/styles.css`).
pub(crate) const PAGE: Colour = hex(0x0b_09_10, 1.0);

/// The two lower corners of the compact overlay, and those of its controls.
pub(crate) const PANEL_RADIUS: f32 = 16.0;
pub(super) const CONTROL_RADIUS: f32 = 8.0;

/// The bar with its line.
pub(super) const BAR: f32 = 64.0;

/// The friends column's width: a share of the overlay's, within these.
const FRIENDS_SHARE: f32 = 0.2;
const FRIENDS_WIDTHS: (f32, f32) = (280.0, 320.0);

/// The block in the middle: how far above the middle it begins, its mark's and its large line's
/// height, and the gaps under the mark, a failure's large line and its note.
const BLOCK_ABOVE: f32 = 112.0;
pub(super) const MARK_HEIGHT: f32 = 64.0;
const UNDER_MARK: f32 = 20.0;
pub(super) const HEADING_HEIGHT: f32 = 28.0;
pub(super) const UNDER_FAILED: f32 = 8.0;
const UNDER_NOTE: f32 = 28.0;

/// The two buttons, and the gap between them.
pub(in crate::pages) const BUTTON: (f32, f32) = (152.0, 36.0);
pub(in crate::pages) const BUTTON_GAP: f32 = 16.0;
/// The widest words of a button.
pub(in crate::pages) const BUTTON_WORDS: f32 = BUTTON.0 - 2.0 * CONTROL_RADIUS;

/// The widest a note is, and the least room beside it.
const NOTE_WIDTH: f32 = 440.0;
const NOTE_SIDE: f32 = 32.0;

/// How long the progress takes along its track.
const SWEEP: Duration = Duration::from_millis(1800);
/// When an opening says that it takes long, and how long that line takes to appear.
const SLOW_AFTER: Duration = Duration::from_secs(6);
const NOTE_FADE: Duration = Duration::from_millis(400);
/// How long the words of a failure take to appear.
const FAILED_FADE: Duration = Duration::from_millis(200);

/// The height of a failure's note as last drawn, in the frame's pixels: the buttons stand under it.
pub(super) static NOTE_HEIGHT: AtomicU32 = AtomicU32::new(0);

/// The page's pixels as the frame's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scale(pub(in crate::pages) f32);

impl Scale {
    pub(crate) fn of(size: (u32, u32)) -> Self {
        Self(size.1 as f32 / frame::fit(size.0, size.1).1 as f32)
    }

    pub(crate) fn px(self, length: f32) -> f32 {
        (length * self.0).round()
    }

    /// The width of a line one pixel wide on the page: never less than one of the frame's.
    pub(in crate::pages) fn line(self) -> f32 {
        self.px(1.0).max(1.0)
    }
}

/// The widest a note may be on this overlay, in the frame's pixels.
pub(super) fn note_width(compact: bool, size: (u32, u32)) -> u32 {
    let scale = Scale::of(size);
    let main = frame::place(compact, size).width as f32 - friends_width(compact, size);
    scale
        .px(NOTE_WIDTH)
        .min(main - 2.0 * scale.px(NOTE_SIDE))
        .max(1.0) as u32
}

fn friends_width(compact: bool, size: (u32, u32)) -> f32 {
    let share = frame::size(compact, size).0 as f32 * FRIENDS_SHARE;
    Scale::of(size).px(share.clamp(FRIENDS_WIDTHS.0, FRIENDS_WIDTHS.1))
}

/// What moves in the opening, at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    /// How much of the line on what takes so long is there, from 0 to 1.
    pub(super) slow: f32,
    /// How much of the words of a failure is there.
    pub(super) failed: f32,
    /// Where the progress is on its way along the track, from 0 to 1; none when nothing may move.
    pub(super) sweep: Option<f32>,
}

impl Look {
    /// At `now`, for an opening that failed at `failed`, if it did.
    pub(crate) fn at(opening: &Opening, failed: Option<Instant>, now: Instant) -> Self {
        let faded = |gone: Duration, over: Duration| {
            if opening.still {
                1.0
            } else {
                (gone.as_secs_f32() / over.as_secs_f32()).min(1.0)
            }
        };
        let gone = now.saturating_duration_since(opening.since);
        let turn = gone.as_secs_f32() / SWEEP.as_secs_f32();
        Self {
            slow: gone
                .checked_sub(SLOW_AFTER)
                .map_or(0.0, |late| faded(late, NOTE_FADE)),
            failed: failed.map_or(1.0, |at| {
                faded(now.saturating_duration_since(at), FAILED_FADE)
            }),
            sweep: (!opening.still).then_some(turn.fract()),
        }
    }
}

/// The overlay's place on the frame, slid as far as it has come, and the parts of it.
pub(super) struct Room {
    pub(super) scale: Scale,
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    /// The left and right edge of the friends column, and of what is beside it.
    pub(super) friends: (f32, f32),
    main: (f32, f32),
    /// Everything reads from right to left, so the friends are on the left.
    pub(super) rtl: bool,
}

impl Room {
    pub(super) fn of(opening: &Opening, size: (u32, u32), rtl: bool) -> Self {
        let Place {
            x, width, height, ..
        } = frame::place(opening.compact, size);
        let (left, width, height) = (x as f32, width as f32, height as f32);
        let right = left + width;
        let column = friends_width(opening.compact, size).min(width);
        let (friends, main) = if rtl {
            ((left, left + column), (left + column, right))
        } else {
            ((right - column, right), (left, right - column))
        };
        Self {
            scale: Scale::of(size),
            left,
            top: (height * opening.share.clamp(0.0, 1.0)).round() - height,
            width,
            height,
            friends,
            main,
            rtl,
        }
    }

    pub(super) fn bottom(&self) -> f32 {
        self.top + self.height
    }

    /// The middle of what is beside the friends column.
    pub(super) fn middle(&self) -> f32 {
        ((self.main.0 + self.main.1) / 2.0).round()
    }

    /// Where the block in the middle begins, with its mark: at the same place in every state.
    pub(super) fn mark(&self) -> f32 {
        let bar = self.scale.px(BAR);
        let middle = ((bar + self.height) / 2.0).round();
        self.top + (middle - self.scale.px(BLOCK_ABOVE)).max(bar)
    }

    pub(super) fn heading(&self) -> f32 {
        self.mark() + self.scale.px(MARK_HEIGHT) + self.scale.px(UNDER_MARK)
    }

    pub(super) fn under_heading(&self) -> f32 {
        self.heading() + self.scale.px(HEADING_HEIGHT)
    }

    /// The buttons of a failure under its note, `note` pixels tall: try again, and close.
    pub(super) fn buttons(&self, note: f32) -> [[f32; 4]; 2] {
        let (width, height) = (self.scale.px(BUTTON.0), self.scale.px(BUTTON.1));
        let gap = self.scale.px(BUTTON_GAP);
        let top =
            self.under_heading() + self.scale.px(UNDER_FAILED) + note + self.scale.px(UNDER_NOTE);
        let first = self.middle() - ((2.0 * width + gap) / 2.0).round();
        let mut places =
            [first, first + width + gap].map(|left| [left, top, left + width, top + height]);
        if self.rtl {
            places.reverse();
        }
        places
    }
}

/// Where the two buttons of a failure are on a frame of size `size`, in its pixels: try again, and
/// close. None while there is no failure, or while they are not on the frame yet.
pub(crate) fn buttons(opening: &Opening, size: (u32, u32)) -> Option<[Panel; 2]> {
    if !matches!(opening.state, State::Failed(_)) || size.0 == 0 || size.1 == 0 {
        return None;
    }
    let room = Room::of(opening, size, super::words::words().rtl);
    let places = room.buttons(NOTE_HEIGHT.load(Ordering::Relaxed) as f32);
    let on_frame = places
        .iter()
        .all(|[left, top, ..]| *left >= 0.0 && *top >= 0.0);
    on_frame.then(|| {
        places.map(|[left, top, right, bottom]| Panel {
            x: left as u32,
            y: top as u32,
            width: (right - left) as u32,
            height: (bottom - top) as u32,
        })
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::pages::social::Why;

    /// Frames from 720p to 4K, ultrawide ones, a tall one and a small one.
    pub(in crate::pages::opening) const FRAMES: [(u32, u32); 8] = [
        (1280, 720),
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
        (3440, 1440),
        (5120, 1440),
        (1920, 1200),
        (1024, 640),
    ];

    pub(in crate::pages::opening) fn opening(state: State, compact: bool) -> Opening {
        Opening {
            share: 1.0,
            since: Instant::now(),
            state,
            page: 0.0,
            compact,
            still: false,
            chosen: 0,
            key_name: "Home".to_owned(),
        }
    }

    #[test]
    fn the_buttons_are_on_the_overlay_beside_each_other_and_only_after_a_failure() {
        for size in FRAMES {
            for compact in [false, true] {
                assert_eq!(buttons(&opening(State::Host, compact), size), None);
                let failed = opening(State::Failed(Why::Late), compact);
                let place = frame::place(compact, size);
                let [again, close] = buttons(&failed, size).expect("two buttons");
                assert!(again.x >= place.x && again.x + again.width <= close.x);
                assert!(close.x + close.width <= place.x + place.width);
                assert!(close.y + close.height <= place.y + place.height, "{size:?}");
                // Not on the frame yet: nothing to click.
                let above = Opening {
                    share: 0.0,
                    ..failed
                };
                assert_eq!(buttons(&above, size), None);
            }
        }
    }

    #[test]
    fn the_friends_change_sides_from_right_to_left() {
        let opening = opening(State::Page, false);
        let room = Room::of(&opening, (1920, 1080), false);
        assert_eq!((room.friends, room.middle()), ((1600.0, 1920.0), 800.0));
        let room = Room::of(&opening, (1920, 1080), true);
        assert_eq!((room.friends, room.middle()), ((0.0, 320.0), 1120.0));
    }

    #[test]
    fn it_says_that_it_takes_long_only_after_a_while() {
        let mut opening = opening(State::Host, false);
        let at = |opening: &Opening, gone: Duration| Look::at(opening, None, opening.since + gone);
        assert_eq!(at(&opening, SLOW_AFTER).slow, 0.0);
        assert_eq!(at(&opening, SLOW_AFTER + NOTE_FADE / 2).slow, 0.5);
        assert_eq!(at(&opening, SLOW_AFTER * 9).slow, 1.0);
        assert!(at(&opening, SWEEP / 2).sweep.is_some());
        opening.still = true;
        assert_eq!(at(&opening, SWEEP / 2).sweep, None);
        assert_eq!(at(&opening, SLOW_AFTER).slow, 1.0);
    }
}
