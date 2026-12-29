// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where each player was, by the server's clock: what a hit is judged against.
use std::collections::VecDeque;

use romevi_session::datagram::CLOSEST_SPACING;

/// How far back positions are kept.
const HISTORY_MS: u32 = 2000;
/// Room for that long at the closest spacing of the games' syncs, and for a few that come together.
const HISTORY_LEN: usize = (HISTORY_MS as u128 / CLOSEST_SPACING.as_millis()) as usize + 8;
/// Where a player was, by the server's clock (milliseconds).
#[derive(Clone, Debug, Default)]
pub(crate) struct History(VecDeque<(u32, [f32; 3])>);

impl History {
    pub(crate) fn push(&mut self, at: u32, position: [f32; 3]) {
        if self.0.len() == HISTORY_LEN {
            self.0.pop_front();
        }
        while self
            .0
            .front()
            .is_some_and(|(then, _)| at.wrapping_sub(*then) > HISTORY_MS)
        {
            self.0.pop_front();
        }
        self.0.push_back((at, position));
    }

    /// Every place kept from `at` on.
    pub(crate) fn since(&self, at: u32) -> impl Iterator<Item = [f32; 3]> + '_ {
        self.0
            .iter()
            .filter(move |(then, _)| then.wrapping_sub(at) as i32 >= 0)
            .map(|(_, place)| *place)
    }

    /// Where the player was at `at`: between the two samples around it, the oldest before
    /// them all and the newest after.
    pub(crate) fn at(&self, at: u32) -> Option<[f32; 3]> {
        let ago = |then: u32| i64::from(at.wrapping_sub(then) as i32);
        let mut before = None;
        for &(then, position) in &self.0 {
            if ago(then) >= 0 {
                before = Some((then, position));
                continue;
            }
            let Some((start, from)) = before else {
                return Some(position);
            };
            let span = then.wrapping_sub(start).max(1) as f32;
            let share = at.wrapping_sub(start) as f32 / span;
            return Some(std::array::from_fn(|i| {
                from[i] + (position[i] - from[i]) * share
            }));
        }
        before.map(|(_, position)| position)
    }
}
