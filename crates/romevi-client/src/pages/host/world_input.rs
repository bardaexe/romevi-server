// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The mouse and the keys for a page in the world (`dui:SetFocus`): the turn from the screen's
//! pages to it and back, the pixel of it the mouse points at, and the presses that are not its.

use std::collections::BTreeSet;

use romevi_nui::ipc::{PHONE_VIEW, ToHost};

use super::input::{At, Input, KEY_CODE, Polled, is_button, word};
use crate::pages::dui::space::View;
use crate::pages::dui::{Spot, pointed};
use crate::pages::phone_apps;

/// What the pages in the world are seen from in the frames now; none while no camera reads.
pub(super) type World = Option<View>;

/// The mouse on a page in the world, from one poll to the next.
#[derive(Default)]
pub(super) struct Pointing {
    /// The DUI whose page was told that it has the player's hands, and whether with the mouse.
    told: Option<(u32, bool)>,
    /// The surface the mouse was on last: with a button held, the one it stays on.
    surface: Option<String>,
    /// The buttons held that went down beside the page, or before it had the mouse: not its.
    pub(super) missed: BTreeSet<u32>,
    /// The polls until a button that is down is one that went down since.
    settling: u8,
}

/// The polls after a page got the mouse in which a button that is down went down before: in the
/// mod the first of them has no buttons at all yet, for they are read only while a page has the mouse.
const SETTLING: u8 = 2;

impl Polled {
    /// The player's hands go to DUI `to` (with the mouse or without), or to the screen's pages or
    /// nobody (none): the words for the host when that is a change. Whoever had them hears what is
    /// held go up; the next one hears only what goes down after.
    pub(super) fn turn_to(&mut self, to: Option<(u32, bool)>, keys: &[u32]) -> Vec<ToHost> {
        let from = self.world.told;
        if from == to {
            return Vec::new();
        }
        let mut words: Vec<ToHost> = std::mem::take(&mut self.held)
            .into_iter()
            .map(|(code, text)| word(code, false, text))
            .collect();
        let held = || keys.iter().map(|key| key & KEY_CODE);
        self.before.extend(held());
        let pointed = self.pointer.take().is_some();
        self.world = Pointing {
            told: to,
            surface: None,
            missed: held().filter(|code| is_button(*code)).collect(),
            settling: SETTLING,
        };
        if let Some((view, _)) = from {
            if pointed {
                words.push(ToHost::MouseLeave);
            }
            if to.is_none_or(|(next, _)| next != view) {
                words.push(ToHost::ViewFocus {
                    view,
                    focus: false,
                    cursor: false,
                });
            }
        }
        if let Some((view, cursor)) = to {
            words.push(ToHost::ViewFocus {
                view,
                focus: true,
                cursor,
            });
        }
        words
    }

    /// Where the mouse points, for whoever has the player's hands.
    pub(super) fn points_at(&mut self, input: &Input, world: Option<World>) -> At {
        let Some((view, _)) = self.world.told else {
            return At::Screen;
        };
        let inside = input.x >= 0 && input.y >= 0 && input.width > 0 && input.height > 0;
        if view == PHONE_VIEW {
            let dragged = self.held.keys().any(|code| is_button(*code));
            let mouse = (input.x as f32, input.y as f32);
            let size = (input.width as f32, input.height as f32);
            return At::Page(
                inside
                    .then(|| phone_apps::pointed(mouse, size, dragged))
                    .flatten(),
            );
        }
        let spot = world.flatten().filter(|_| inside).and_then(|seen| {
            // The middle of the pixel the mouse is on.
            let share = |at: i32, size: u32| (at as f32 + 0.5) / size as f32;
            let share = (share(input.x, input.width), share(input.y, input.height));
            let dragged = self.held.keys().any(|code| is_button(*code));
            let held = self.world.surface.as_deref().filter(|_| dragged);
            pointed(view, &seen, share, held)
        });
        At::Page(spot.map(|Spot { surface, at }| {
            self.world.surface = Some(surface);
            at
        }))
    }

    /// The buttons held now, while a page in the world has the mouse: one that goes down with the
    /// mouse not `on` the page is not the page's until it is let go, wherever the mouse goes.
    pub(super) fn missed(&mut self, keys: &[u32], on: bool) {
        let down: BTreeSet<u32> = keys
            .iter()
            .map(|key| key & KEY_CODE)
            .filter(|code| is_button(*code))
            .collect();
        self.world.missed.retain(|code| down.contains(code));
        let settling = self.world.settling > 0;
        self.world.settling = self.world.settling.saturating_sub(1);
        if !on || settling {
            let fresh = down.iter().filter(|code| !self.held.contains_key(code));
            self.world.missed.extend(fresh);
        }
    }
}

#[cfg(test)]
#[path = "world_input_tests.rs"]
mod tests;
