// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How look orders end: the game's answers, the deadlines, and a game or a player gone.
use super::{Asked, Looks, Outcome, Settled};
use romevi_session::MAX_LOOK_PIECES;
use std::time::Instant;

impl Looks {
    /// Player `player`'s game answered `token`: how it ended, or none when no order of that
    /// token waits for this player. At most [`MAX_LOOK_PIECES`] missing pieces are kept.
    pub(crate) fn answered(
        &mut self,
        player: u64,
        token: u32,
        made: bool,
        mut missing: Vec<u32>,
    ) -> Option<Settled> {
        if self.pending.get(&token)?.player != player {
            return None;
        }
        let pending = self.pending.remove(&token)?;
        missing.truncate(MAX_LOOK_PIECES);
        let changed = match (&pending.asked, made) {
            (Asked::Become(look), true) => {
                self.current.insert(player, look.clone());
                true
            }
            (Asked::Clear, true) => self.current.remove(&player).is_some(),
            _ => false,
        };
        if pending.asked == Asked::Join {
            self.released.insert(player);
        }
        Some(Settled {
            token,
            player,
            asked: pending.asked,
            outcome: Outcome::Answered { made, missing },
            changed,
        })
    }

    /// The orders not answered by `now`.
    pub(crate) fn expired(&mut self, now: Instant) -> Vec<Settled> {
        let late: Vec<u32> = self
            .pending
            .iter()
            .filter(|(_, pending)| pending.deadline <= now)
            .map(|(token, _)| *token)
            .collect();
        self.end(late, Outcome::TimedOut)
    }

    fn end(&mut self, tokens: Vec<u32>, outcome: Outcome) -> Vec<Settled> {
        let mut ended = Vec::new();
        for token in tokens {
            let Some(pending) = self.pending.remove(&token) else {
                continue;
            };
            if pending.asked == Asked::Join {
                self.released.insert(pending.player);
            }
            ended.push(Settled {
                token,
                player: pending.player,
                asked: pending.asked,
                outcome: outcome.clone(),
                changed: false,
            });
        }
        ended
    }

    fn tokens_of(&self, player: u64) -> Vec<u32> {
        self.pending
            .iter()
            .filter(|(_, pending)| pending.player == player)
            .map(|(token, _)| *token)
            .collect()
    }

    /// Player `player`'s game reconnected: the orders it was to answer are gone, and so are the
    /// holds on their spawn. Their look stays (it is made again once the game is back).
    pub(crate) fn reconnected(&mut self, player: u64) -> Vec<Settled> {
        self.holds.retain(|(held, _)| *held != player);
        // The person shown was the old game's.
        self.previews.remove(&player);
        let tokens = self.tokens_of(player);
        let ended = self.end(tokens, Outcome::Gone);
        // Their spawn went with the game: nothing waits to be released.
        self.released.remove(&player);
        ended
    }

    /// Player `player` left: everything about them goes.
    pub(crate) fn left(&mut self, player: u64) -> Vec<Settled> {
        let ended = self.reconnected(player);
        self.current.remove(&player);
        ended
    }
}
