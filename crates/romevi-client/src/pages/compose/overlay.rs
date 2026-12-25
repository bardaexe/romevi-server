// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's own overlay (`crate::pages::social`), drawn over everything else in the frame: its
//! host's picture stretched over its place, which is the whole screen or a panel that hangs from the
//! top, moved up by what of it is not down yet. The page itself does not move: a quad costs
//! nothing, a page that slides is drawn again each time.

use std::ffi::c_void;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use romevi_nui::shm::Picture;
use romevi_nui::social::frame::{self, Place};
use romevi_nui::social::{PICTURE_CLOSED, PICTURE_COMPACT};
use windows::Win32::Graphics::Direct3D12::*;

use super::Present;
use super::device::{Compose, Texture};
use super::tally::Seen;
use super::upload::{Uploads, take};
use crate::pages::dui::Memory;
use crate::pages::opening::{PAGE, PANEL_RADIUS, Scale, Shape, WHITE, rounded};
use crate::pages::social::Shown;

/// How long the open overlay takes from full to compact, or back.
const FOLD: Duration = Duration::from_millis(200);

/// The overlay's picture on the graphics card.
#[derive(Default)]
pub(super) struct Overlay {
    texture: Option<Texture>,
    uploads: Uploads,
    /// Which of its host's pictures the texture holds (`romevi_nui::social::PICTURE_OPEN`,
    /// `PICTURE_COMPACT` or `PICTURE_CLOSED`), so that one is never shown as another.
    of: u32,
    /// The memory it came from: another host counts its pictures from the beginning again.
    from: Weak<Memory>,
    /// It goes from this outline to its own, since then.
    fold: Option<(Outline, Instant)>,
}

/// What of the frame the open overlay covers: from the middle of the top edge, so its width and
/// height, and the radius of its lower corners. In the frame's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Outline {
    width: f32,
    height: f32,
    radius: f32,
}

impl Outline {
    fn of(picture: u32, size: (u32, u32)) -> Self {
        let compact = picture == PICTURE_COMPACT;
        let place = frame::place(compact, size);
        Self {
            width: place.width as f32,
            height: place.height as f32,
            radius: if compact {
                Scale::of(size).px(PANEL_RADIUS)
            } else {
                0.0
            },
        }
    }

    /// `share` of the way from this one to `to`.
    fn towards(self, to: Self, share: f32) -> Self {
        let between = |from: f32, to: f32| from + (to - from) * share;
        Self {
            width: between(self.width, to.width),
            height: between(self.height, to.height),
            radius: between(self.radius, to.radius),
        }
    }
}

/// How far a change has come after `share` of its time: fast first, slow at the end.
fn eased(share: f32) -> f32 {
    1.0 - (1.0 - share.clamp(0.0, 1.0)).powi(3)
}

/// The picture's place, as much of it as is within `outline`, `share` of the way down and `over` opaque.
fn shape(place: Place, outline: Outline, frame: (u32, u32), share: f32, over: f32) -> Shape {
    let middle = frame.0 as f32 / 2.0;
    let (left, width) = (place.x as f32, place.width as f32);
    let (height, right) = (place.height as f32, left + width);
    let from = (middle - outline.width / 2.0).round().max(left);
    let to = (middle + outline.width / 2.0).round().min(right);
    let down = outline.height.round().min(height);
    let up_by = (down * share.clamp(0.0, 1.0)).round() - down;
    Shape {
        part: [
            (from - left) / width,
            0.0,
            (to - left) / width,
            down / height,
        ],
        picture: 1,
        ..rounded(
            [from, up_by, to, up_by + down],
            [0.0, outline.radius],
            [WHITE[0], WHITE[1], WHITE[2], over.clamp(0.0, 1.0)],
        )
    }
}

/// All of `outline` in the page's colour.
fn under(outline: Outline, frame: (u32, u32)) -> Shape {
    let (middle, half) = (frame.0 as f32 / 2.0, outline.width / 2.0);
    let (left, right) = ((middle - half).round(), (middle + half).round());
    let rect = [left, 0.0, right, outline.height.round()];
    rounded(rect, [0.0, outline.radius], PAGE)
}

impl Compose {
    /// Record the overlay's draw into `list` at `now`: its newest picture taken if `shown` lets it,
    /// then blended over the frame, slid as far as it has come. True when it was drawn.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn draw_overlay(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        present: &Present,
        shown: &Shown,
        now: Instant,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<bool> {
        let size = (present.width, present.height);
        if shown.fresh {
            let (before, outline) = (self.overlay.of, self.overlay.outline(size, now));
            // SAFETY: the caller's contract.
            unsafe { self.overlay.take(device, list, shown, keep) }?;
            self.overlay.turned(before, outline, shown, now);
        }
        // While one shape's first picture is on its way the other's stays.
        let same = (self.overlay.of == PICTURE_CLOSED) == (shown.of == PICTURE_CLOSED);
        let Some(texture) = self
            .overlay
            .texture
            .as_ref()
            .filter(|_| same && shown.share > 0.0 && shown.over > 0.0)
        else {
            return Ok(false);
        };
        let resource = texture.resource.clone();
        let place = frame::place(self.overlay.of == PICTURE_COMPACT, size);
        let outline = self.overlay.outline(size, now);
        let page = shape(place, outline, size, shown.share, shown.over);
        // On its way to the smaller shape: the page's colour where its picture no longer is.
        let larger = outline.width > place.width as f32;
        let shapes = [under(outline, size), page];
        let shapes = if larger { &shapes[..] } else { &shapes[1..] };
        // SAFETY: the caller's contract; the texture rests readable by pixel shaders.
        Ok(unsafe {
            self.draw_shapes(device, list, target, present, Some(&resource), shapes, keep)
        })
    }
}

impl Overlay {
    pub(super) fn forget(&mut self) {
        self.texture.iter_mut().for_each(Texture::forget);
    }

    /// The picture held, for the count of the frames that show it.
    pub(super) fn seen(&self) -> Option<Seen> {
        let moves = self.from.upgrade()?.0.frames_wanted();
        Some(Seen::of(self.texture.as_ref()?, moves))
    }

    /// What the overlay covers at `now`.
    fn outline(&self, size: (u32, u32), now: Instant) -> Outline {
        let own = Outline::of(self.of, size);
        let Some((from, since)) = self.fold else {
            return own;
        };
        let gone = now.saturating_duration_since(since).as_secs_f32();
        from.towards(own, eased(gone / FOLD.as_secs_f32()))
    }

    /// The picture taken for `shown` is of another state than the one `before`, which covered
    /// `outline`: from full to compact, or back, it goes there in a moment.
    fn turned(&mut self, before: u32, outline: Outline, shown: &Shown, now: Instant) {
        if self.of == before {
            return;
        }
        let open = before != PICTURE_CLOSED && self.of != PICTURE_CLOSED;
        let there = shown.share >= 1.0 && shown.over >= 1.0;
        self.fold = (open && there && !shown.still).then_some((outline, now));
    }

    /// Upload the host's newest picture if it is of the state shown and not the one held.
    ///
    /// # Safety
    /// As [`Compose::draw`].
    unsafe fn take(
        &mut self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        shown: &Shown,
        keep: &dyn Fn(*mut c_void),
    ) -> windows::core::Result<()> {
        let picture = &shown.picture.0;
        // An open overlay whose picture has nothing to see is a page between two of them: what it
        // showed before stays.
        let good =
            |peek: &Picture| peek.state == shown.of && (peek.visible || shown.of == PICTURE_CLOSED);
        let Some(peek) = picture.peek().filter(good) else {
            return Ok(());
        };
        let held = self
            .texture
            .as_ref()
            .is_some_and(|texture| texture.sequence == peek.sequence);
        let same = std::ptr::eq(self.from.as_ptr(), Arc::as_ptr(&shown.picture));
        if held && same && self.of == shown.of {
            return Ok(());
        }
        // SAFETY: the caller's contract; the overlay is uploaded at most once a frame.
        let taken = unsafe {
            take(
                device,
                list,
                &mut self.texture,
                &mut self.uploads,
                picture,
                (peek, same),
                keep,
            )
        }?;
        if taken {
            self.of = shown.of;
            self.from = Arc::downgrade(&shown.picture);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use romevi_nui::social::PICTURE_OPEN;

    use super::*;

    const FRAME: (u32, u32) = (1920, 1080);

    fn whole(of: u32, share: f32) -> Shape {
        let place = frame::place(of == PICTURE_COMPACT, FRAME);
        shape(place, Outline::of(of, FRAME), FRAME, share, 1.0)
    }

    #[test]
    fn the_overlay_comes_down_from_the_top_edge_over_its_own_height() {
        let rect = |of, share| whole(of, share).rect;
        assert_eq!(rect(PICTURE_OPEN, 0.0), [0.0, -1080.0, 1920.0, 0.0]);
        assert_eq!(rect(PICTURE_OPEN, 0.25), [0.0, -810.0, 1920.0, 270.0]);
        assert_eq!(rect(PICTURE_OPEN, 7.0), [0.0, 0.0, 1920.0, 1080.0]);
        assert_eq!(rect(PICTURE_COMPACT, 0.5), [520.0, -320.0, 1400.0, 320.0]);
        assert_eq!(whole(PICTURE_COMPACT, 1.0).radii, [0.0, 16.0]);
        assert_eq!(whole(PICTURE_COMPACT, 1.0).part, [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn from_one_shape_to_the_other_the_picture_is_clipped_and_never_stretched() {
        let (full, panel) = (
            Outline::of(PICTURE_OPEN, FRAME),
            Outline::of(PICTURE_COMPACT, FRAME),
        );
        let half = panel.towards(full, 0.5);
        // The full page, as much as is uncovered: a pixel of it on a pixel of the frame.
        let shape = shape(frame::place(false, FRAME), half, FRAME, 1.0, 1.0);
        assert_eq!(shape.rect, [260.0, 0.0, 1660.0, 860.0]);
        let of_page = [260.0 / 1920.0, 0.0, 1660.0 / 1920.0, 860.0 / 1080.0];
        assert_eq!(shape.part, of_page);
        assert_eq!(shape.radii, [0.0, 8.0]);
        assert_eq!((eased(0.0), eased(1.0)), (0.0, 1.0));
    }
}
