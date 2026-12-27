// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What is known of the game's depth pictures: which is the world's, the copies made of it, and
//! which of those is the newest whose list is submitted.

use romevi_game::viewport::Eye;
use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::shape::Shape;
use super::{State, WorldDepth};
use crate::pages::dui::space::View;

/// Presents after which the most used depth picture is looked for again.
pub(super) const WINDOW: u64 = 30;
/// Presents the pages in the world wait for depth, the first or the next, before they are drawn
/// without.
pub(super) const PATIENCE: u64 = 120;
/// A copy this many presents old is still the current one; an older one only while the camera
/// stands still (a paused game draws no new depth). With frame generation up to six presents show
/// one frame of the game: enough for two of those, or the pages would come before everything and go
/// back again when one frame is late.
pub(super) const FRESH: u64 = 16;
/// The most copies kept: the one shown, those of lists on their way, and one to write.
pub(super) const MOST_SLOTS: usize = 4;
/// The most lists with a copy that are waited for; more were thrown away unsubmitted.
pub(super) const MOST_PENDING: usize = 16;
/// Presents a texture no longer used is kept, for lists that still run.
pub(super) const RETIRED_FOR: u64 = 240;
/// The depth picture followed is left for another that is used more than this many times as much.
pub(super) const CLEARLY_MORE: u32 = 2;

/// One copy, and the camera of the frame it holds (none: nothing yet).
pub(super) struct Slot {
    pub(super) texture: ID3D12Resource,
    pub(super) eye: Option<Eye>,
    /// The count of copies when it was last written.
    pub(super) written: u64,
}

/// What is known of the game's depth pictures.
pub(super) struct Follow {
    /// The device's methods could not be followed: no depth in this game run.
    pub(super) refused: bool,
    /// Presents since a page came into the world.
    pub(super) presents: u64,
    /// Depth pictures by address, and how often the game used each in this window.
    pub(super) counts: Vec<(usize, u32)>,
    /// Whether the game used one since the last present: it draws the world.
    pub(super) used: bool,
    /// The world's.
    pub(super) main: Option<usize>,
    pub(super) shape: Option<Shape>,
    pub(super) slots: Vec<Slot>,
    pub(super) copies: u64,
    /// Lists with a copy that are not submitted yet, and the slot each writes.
    pub(super) pending: Vec<(usize, usize)>,
    /// The slot written last by a list submitted, and the present count then.
    pub(super) ready: Option<(usize, u64)>,
    /// Textures no longer used, and the present count when they were let go.
    pub(super) retired: Vec<(u64, ID3D12Resource)>,
    /// What the log was told last: with depth, or without.
    pub(super) told: Option<bool>,
}

// SAFETY: Direct3D 12 objects are free-threaded; the rest is plain data.
unsafe impl Send for Follow {}

impl Follow {
    pub(super) const fn new() -> Self {
        Self {
            refused: false,
            presents: 0,
            counts: Vec::new(),
            used: false,
            main: None,
            shape: None,
            slots: Vec::new(),
            copies: 0,
            pending: Vec::new(),
            ready: None,
            retired: Vec::new(),
            told: None,
        }
    }

    /// Start over: what was seen before says nothing of now. Textures wait for lists that may
    /// still run.
    pub(super) fn begin(&mut self) {
        self.counts.clear();
        self.main = None;
        self.let_go();
        for (at, _) in &mut self.retired {
            *at = 0;
        }
        self.presents = 0;
    }

    /// No copy is used any more.
    pub(super) fn let_go(&mut self) {
        let now = self.presents;
        self.retired
            .extend(self.slots.drain(..).map(|slot| (now, slot.texture)));
        self.pending.clear();
        self.ready = None;
        self.shape = None;
    }

    pub(super) fn presented(&mut self) {
        self.presents += 1;
        let now = self.presents;
        self.retired.retain(|(at, _)| now - at <= RETIRED_FOR);
        if now.is_multiple_of(WINDOW) {
            self.look();
        }
    }

    /// The game used the depth picture at `address`.
    pub(super) fn count(&mut self, address: usize) {
        self.used = true;
        match self.counts.iter_mut().find(|(at, _)| *at == address) {
            Some((_, uses)) => *uses += 1,
            None => self.counts.push((address, 1)),
        }
    }

    /// Follow the depth picture this window used most.
    pub(super) fn look(&mut self) {
        let chosen = choose(self.main, &self.counts);
        if chosen != self.main && chosen.is_some() {
            let mut uses: Vec<u32> = self.counts.iter().map(|(_, uses)| *uses).collect();
            uses.sort_unstable_by(|a, b| b.cmp(a));
            tracing::info!(
                "pages in the world: the game's depth picture is followed (of {} of its size, used \
                 {uses:?} times in {WINDOW} frames)",
                uses.len()
            );
            self.main = chosen;
        }
        self.counts.clear();
    }

    /// The slot a copy of the frame seen from `eye` goes in: the one that frame has already, a
    /// new one while there are few (`None` in the answer's place), or the one written longest ago
    /// that nothing waits for.
    pub(super) fn slot_for(&self, eye: &Eye) -> Option<Place> {
        if let Some(same) = self.slots.iter().position(|slot| slot.eye == Some(*eye)) {
            return Some(Place::Kept(same));
        }
        if self.slots.len() < MOST_SLOTS {
            return Some(Place::New);
        }
        let shown = self.ready.map(|(slot, _)| slot);
        (0..self.slots.len())
            .filter(|slot| Some(*slot) != shown)
            .filter(|slot| self.pending.iter().all(|(_, waits)| waits != slot))
            .min_by_key(|slot| self.slots[*slot].written)
            .map(Place::Kept)
    }

    /// `list` writes `slot` once it runs.
    pub(super) fn recorded(&mut self, list: usize, slot: usize, eye: Eye) {
        self.copies += 1;
        self.slots[slot].eye = Some(eye);
        self.slots[slot].written = self.copies;
        self.pending.retain(|waits| *waits != (list, slot));
        if self.pending.len() >= MOST_PENDING {
            self.pending.remove(0);
        }
        self.pending.push((list, slot));
    }

    /// `list` was submitted: what it writes is there for every list after it.
    pub(super) fn submitted(&mut self, list: usize) {
        let now = self.presents;
        let mut ready = self.ready;
        self.pending.retain(|(waits, slot)| {
            if *waits == list {
                ready = Some((*slot, now));
            }
            *waits != list
        });
        self.ready = ready;
    }

    /// The copy of the frame seen from `eye`, once its list is submitted.
    pub(super) fn of(&mut self, eye: &Eye) -> Option<WorldDepth> {
        let at = self.slots.iter().position(|slot| slot.eye == Some(*eye))?;
        if self.pending.iter().any(|(_, waits)| *waits == at) {
            return None;
        }
        self.tell(eye);
        Some(WorldDepth {
            texture: self.slots[at].texture.clone(),
            format: self.shape?.family.read,
            eye: *eye,
        })
    }

    /// Say once that there is depth.
    fn tell(&mut self, eye: &Eye) {
        if self.told != Some(true) {
            self.told = Some(true);
            tracing::info!(
                "pages in the world: what stands nearer hides them (the world drawn at {}x{}, \
                 near {} m, far {} m)",
                eye.size[0],
                eye.size[1],
                eye.near,
                eye.far
            );
        }
    }

    pub(super) fn state(&mut self, now: Option<&View>) -> State {
        let held = self.ready.and_then(|(slot, at)| {
            let slot = &self.slots[slot];
            let eye = slot.eye?;
            let current = self.presents.saturating_sub(at) <= FRESH
                || now.is_some_and(|now| now.is_near(&View::from(&eye)));
            Some(WorldDepth {
                texture: slot.texture.clone(),
                format: self.shape.filter(|_| current)?.family.read,
                eye,
            })
        });
        if let Some(held) = held {
            self.tell(&held.eye);
            return State::Behind(held);
        }
        // Also for a moment without: where the camera cuts away, or a frame takes long.
        let since = self.ready.map_or(0, |(_, at)| at);
        if !self.refused && self.presents.saturating_sub(since) < PATIENCE {
            return State::Wait;
        }
        if self.told != Some(false) {
            self.told = Some(false);
            tracing::warn!(
                "pages in the world: they are drawn over the picture, also over what stands in \
                 front of them: {} ({:?})",
                if self.refused {
                    "the graphics device could not be followed"
                } else if self.ready.is_some() {
                    "the game's depth picture is not drawn any more"
                } else if self.main.is_some() {
                    "the game's depth picture could not be copied"
                } else {
                    "no depth picture of the world was found"
                },
                *super::hook::heard()
            );
        }
        State::Over
    }
}

/// Where a copy goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Kept(usize),
    New,
}

/// The depth picture to follow: the most used, but the one followed (`main`) as long as it is not
/// clearly behind. With none used, as before.
pub(super) fn choose(main: Option<usize>, counts: &[(usize, u32)]) -> Option<usize> {
    let Some((most, uses)) = counts.iter().copied().max_by_key(|(_, uses)| *uses) else {
        return main;
    };
    let kept = counts
        .iter()
        .find(|(address, _)| Some(*address) == main)
        .is_some_and(|(_, own)| own.saturating_mul(CLEARLY_MORE) >= uses);
    if kept { main } else { Some(most) }
}
