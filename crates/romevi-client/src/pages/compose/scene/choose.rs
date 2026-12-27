// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which of the game's textures is its finished picture of the world, and after which of its lists
//! that picture is whole and nothing is laid over it. Plain state: no Direct3D here.
//!
//! The game draws the world into a picture of its own light, brings that to the size of the screen,
//! exposes and colours it into the picture followed here, and gives that to be read; later lists
//! lay the HUD over it. The picture is the largest of its kind. Every frame begins it anew, what
//! was in it before thrown away, and may draw into it once more: its place is the first in a frame.

/// Presents after which the picture is looked for again.
pub(super) const WINDOW: u64 = 30;
/// How far a picture's proportions may be from the camera's: the game rounds the size it draws the
/// world at to whole tiles.
const PROPORTIONS: f32 = 0.05;
/// The most lists kept that are not submitted; more were thrown away.
const MOST_LISTS: usize = 16;

/// Whether a picture of `size` can be the world's, drawn at `drawn`: no smaller, and as wide for
/// its height.
pub(super) fn fits(size: [u32; 2], drawn: [u32; 2]) -> bool {
    let wide = |[width, height]: [u32; 2]| width as f32 / height.max(1) as f32;
    size[0] >= drawn[0]
        && size[1] >= drawn[1]
        && (wide(size) / wide(drawn).max(f32::EPSILON) - 1.0).abs() <= PROPORTIONS
}

/// What a list does to a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// It begins to draw into it, and what was in it is thrown away.
    Anew,
    /// It begins to draw into it, over what is there.
    Again,
    /// It is done drawing into it, and gives it to be read.
    Done,
}

/// A picture that may be the world's.
struct Seen {
    address: usize,
    size: [u32; 2],
    /// How often it was given to be read in this window.
    done: u32,
}

/// What a list on its way does to the world's picture.
struct Steps<T> {
    list: usize,
    anew: bool,
    last: Step,
    /// What is known at the last step.
    what: T,
}

/// The pictures seen, the one followed, and what the lists on their way do to that one.
pub(super) struct Pictures<T> {
    seen: Vec<Seen>,
    main: Option<usize>,
    lists: Vec<Steps<T>>,
    /// Whether the picture was begun anew since the last place taken.
    begun: bool,
}

impl<T> Pictures<T> {
    pub(super) const fn new() -> Self {
        Self {
            seen: Vec::new(),
            main: None,
            lists: Vec::new(),
            begun: false,
        }
    }

    /// `list` takes a `step` with the picture at `address`, of `size`. True when that is the
    /// world's: then `what` is known of it once the list is submitted.
    pub(super) fn takes(
        &mut self,
        list: usize,
        (address, size): (usize, [u32; 2]),
        step: Step,
        what: T,
    ) -> bool {
        let done = u32::from(step == Step::Done);
        match self.seen.iter_mut().find(|seen| seen.address == address) {
            Some(seen) => (seen.size, seen.done) = (size, seen.done + done),
            None => self.seen.push(Seen {
                address,
                size,
                done,
            }),
        }
        if self.main != Some(address) {
            return false;
        }
        let anew = step == Step::Anew;
        if let Some(steps) = self.lists.iter_mut().find(|steps| steps.list == list) {
            (steps.last, steps.what) = (step, what);
            steps.anew |= anew;
            return true;
        }
        if self.lists.len() >= MOST_LISTS {
            self.lists.remove(0);
        }
        self.lists.push(Steps {
            list,
            anew,
            last: step,
            what,
        });
        true
    }

    /// Whether a list on its way does something to the world's picture.
    pub(super) fn waits(&self) -> bool {
        !self.lists.is_empty()
    }

    /// The first of `lists`, about to be submitted, that leaves the world's picture done, and what
    /// is known there: the pages' place is right after it, once for each time the picture is begun
    /// anew.
    pub(super) fn take(&mut self, lists: &[usize]) -> Option<(usize, T)> {
        let mut found = None;
        for (index, list) in lists.iter().enumerate() {
            let Some(at) = self.lists.iter().position(|steps| steps.list == *list) else {
                continue;
            };
            let steps = self.lists.remove(at);
            self.begun |= steps.anew;
            if self.begun && steps.last == Step::Done && found.is_none() {
                self.begun = false;
                found = Some((index, steps.what));
            }
        }
        found
    }

    /// The window is over: follow the largest picture given to be read in it, and of two as large
    /// the one given less often. With none seen, as before.
    pub(super) fn look(&mut self) {
        let area = |seen: &Seen| u64::from(seen.size[0]) * u64::from(seen.size[1]);
        let best = self
            .seen
            .iter()
            .filter(|seen| seen.done > 0)
            .max_by_key(|seen| (area(seen), std::cmp::Reverse(seen.done)))
            .map(|seen| seen.address);
        self.seen.clear();
        if best.is_some() && best != self.main {
            self.main = best;
            self.lists.clear();
            self.begun = false;
        }
    }

    /// Start over.
    pub(super) fn begin(&mut self) {
        *self = Self::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRAWN: [u32; 2] = [1280, 720];
    const SCREEN: [u32; 2] = [1920, 1080];
    /// The world's picture, and a smaller one.
    const WORLD: (usize, [u32; 2]) = (2, SCREEN);
    const OTHER: (usize, [u32; 2]) = (1, DRAWN);

    /// One frame of the game, in five lists from `first` on: the world's picture is begun anew,
    /// done, drawn into again, and done again; the smaller one goes the same way in one list.
    fn frame(pictures: &mut Pictures<u32>, first: usize) -> [bool; 4] {
        for step in [Step::Anew, Step::Done] {
            assert!(!pictures.takes(first + 1, OTHER, step, 0));
        }
        [
            pictures.takes(first, WORLD, Step::Anew, 5),
            pictures.takes(first + 2, WORLD, Step::Done, 6),
            pictures.takes(first + 3, WORLD, Step::Again, 7),
            pictures.takes(first + 4, WORLD, Step::Done, 8),
        ]
    }

    /// Pictures that know the world's.
    fn known() -> Pictures<u32> {
        let mut pictures = Pictures::new();
        assert_eq!(frame(&mut pictures, 10), [false; 4]);
        pictures.look();
        assert_eq!(pictures.main, Some(WORLD.0));
        assert!(!pictures.waits());
        pictures
    }

    #[test]
    fn the_largest_picture_is_the_world_s() {
        let mut pictures = known();
        assert_eq!(frame(&mut pictures, 20), [true; 4]);
        pictures.look();
        assert_eq!(pictures.main, Some(WORLD.0));
        // A window without any (a menu that stops the world) changes nothing.
        pictures.look();
        assert_eq!(pictures.main, Some(WORLD.0));
    }

    #[test]
    fn the_place_is_right_after_the_first_list_of_a_frame_that_leaves_it_done() {
        let mut pictures = known();
        frame(&mut pictures, 20);
        assert_eq!(pictures.take(&[20, 21]), None);
        assert_eq!(pictures.take(&[9, 22]), Some((1, 6)));
        assert_eq!(pictures.take(&[23, 24]), None, "one place a frame");
        assert!(!pictures.waits());
        // All of the next frame at once.
        frame(&mut pictures, 30);
        assert_eq!(pictures.take(&[30, 31, 32, 33, 34]), Some((2, 6)));
        assert!(!pictures.waits());
    }

    #[test]
    fn a_picture_not_begun_anew_has_no_place() {
        let mut pictures = known();
        pictures.takes(20, WORLD, Step::Again, 1);
        pictures.takes(21, WORLD, Step::Done, 1);
        assert_eq!(pictures.take(&[20, 21]), None);
    }

    #[test]
    fn what_a_list_does_last_counts() {
        let mut pictures = known();
        // Still being drawn into when the list ends: the place is after the next.
        for step in [Step::Anew, Step::Done, Step::Again] {
            pictures.takes(50, WORLD, step, 1);
        }
        pictures.takes(51, WORLD, Step::Done, 2);
        assert_eq!(pictures.take(&[50, 51]), Some((1, 2)));
        // Submitted and opened again, the same list is another one; all of it in one list.
        pictures.takes(50, WORLD, Step::Anew, 3);
        pictures.takes(50, WORLD, Step::Done, 4);
        assert_eq!(pictures.take(&[50]), Some((0, 4)));
    }

    #[test]
    fn lists_never_submitted_do_not_pile_up() {
        let mut pictures = known();
        for list in 100..200 {
            pictures.takes(list, WORLD, Step::Again, 1);
        }
        assert_eq!(pictures.lists.len(), MOST_LISTS);
    }

    #[test]
    fn only_a_picture_as_large_and_as_wide_as_the_world_fits() {
        assert!(fits(SCREEN, DRAWN) && fits(DRAWN, DRAWN));
        // Drawn at a half of 1920 by 1080, in whole tiles of 16.
        assert!(fits(SCREEN, [960, 544]));
        assert!(!fits([640, 360], DRAWN));
        assert!(!fits([2048, 2048], DRAWN));
    }
}
