// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Looks: who each player is drawn as ([`romevi_session::Look`]), and the spawn hold.
//!
//! - **A player's look** is the one their game made last (`player:SetSkin`), or the one kept for
//!   their portal account from the moment they join. None: the game's own character.
//! - **Orders and answers.** Each look order to a player's own game (`look`, `lookPreview`) has
//!   a token; the game answers it (`look.made`) and only an answer from that player's game, for
//!   a token still waited on, counts. A made `look` changes the player's look, which every game
//!   hears (`looks`); every game hears all of them when its push stream opens.
//! - **Joining with a look.** Once a returning player's game is in free roam, it is ordered to
//!   make their look, and a spawn a resource ordered waits until it answered or
//!   [`JOIN_WAIT`] passed, so nobody sees the game's own character first.
//! - **The spawn hold.** A resource may hold a player's spawn (its own screen before the
//!   spawn): while any resource holds, a spawn ordered for the player waits. A hold goes when
//!   its resource lets go or stops, and when the player leaves or their game reconnects. The
//!   player's game is told when its spawn becomes held and when it is let go (`spawnHeld`), so
//!   its loading screen comes down for the resource's screen.
//!
//! Pure rules: the time is an argument, the host (`resources::host`) carries them out and the
//! hub keeps the looks of accounts (`app::looks`).
use romevi_session::Look;
use romevi_session::order::{Become, LookPreview, Order};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

mod answers;
mod drawn;
mod holds;
#[cfg(test)]
mod tests;

/// How long a spawn waits for a returning player's game to make their kept look. A game that
/// cannot make it still spawns: drawn as the game's own character.
pub(crate) const JOIN_WAIT: Duration = Duration::from_secs(20);
/// How long a game has to answer a look order before the resource that asked hears
/// `'timeout'`: a change waits up to 8 seconds after the one before it, then the model loads
/// and the pieces go on one a frame.
pub(crate) const ANSWER_WITHIN: Duration = Duration::from_secs(60);

/// What a look order asked of a player's game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Become this look (`player:SetSkin`).
    Become(Look),
    /// Back to the game's own character (`player:ClearSkin`).
    Clear,
    /// A person only the player sees, or none (`player:PreviewSkin`).
    Preview,
    /// Make the look kept for their account, before the spawn (the server's own).
    Join,
}

/// A look order waiting for its answer.
#[derive(Clone, Debug)]
struct Pending {
    player: u64,
    asked: Asked,
    deadline: Instant,
}

/// How a look order ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The game answered: made (with the pieces it refused) or not.
    Answered { made: bool, missing: Vec<u32> },
    /// The game answered not made while a newer order of the same kind to that player waits:
    /// replaced before it was carried out, not a failure.
    Replaced,
    /// No answer in [`ANSWER_WITHIN`] (or, for [`Asked::Join`], [`JOIN_WAIT`]).
    TimedOut,
    /// The player left, or their game reconnected (the game that would answer is gone).
    Gone,
}

/// A look order that ended: its token, its player, what it asked, how it ended, and whether
/// the player's look changed (every game is to hear it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settled {
    pub token: u32,
    pub player: u64,
    pub asked: Asked,
    pub outcome: Outcome,
    pub changed: bool,
}

/// The looks of the players on the server, the orders waiting for answers, and the holds.
#[derive(Debug, Default)]
pub(crate) struct Looks {
    current: BTreeMap<u64, Look>,
    pending: BTreeMap<u32, Pending>,
    last_token: u32,
    /// `(player, resource)`: the resources holding each player's spawn.
    holds: BTreeSet<(u64, String)>,
    /// Players whose spawn may go now that a hold or a wait ended, until the host takes them.
    released: BTreeSet<u64>,
    /// The resource whose person each player is shown ([`Looks::preview`]).
    previews: BTreeMap<u64, String>,
    /// The players whose game was last told that their spawn is held ([`Looks::take_hold_changes`]).
    told_held: BTreeSet<u64>,
}

impl Looks {
    fn token(&mut self) -> u32 {
        // 0 is never a token.
        self.last_token = self.last_token.checked_add(1).unwrap_or(1);
        self.last_token
    }

    fn ask(&mut self, player: u64, asked: Asked, deadline: Instant) -> u32 {
        let token = self.token();
        self.pending.insert(
            token,
            Pending {
                player,
                asked,
                deadline,
            },
        );
        token
    }

    /// Player `player` joined: their look is `kept` (their account's), or none.
    pub(crate) fn joined(&mut self, player: u64, kept: Option<Look>) {
        match kept {
            Some(look) => self.current.insert(player, look),
            None => self.current.remove(&player),
        };
    }

    /// The look player `player` has: none for the game's own character.
    pub(crate) fn current(&self, player: u64) -> Option<&Look> {
        self.current.get(&player)
    }

    /// Order player `player`'s game to become `look` (checked): its token and the order. The
    /// look is theirs once the game answers that it made it.
    pub(crate) fn become_look(&mut self, player: u64, look: Look, now: Instant) -> (u32, Order) {
        let (model, pieces, variants) = (look.model, look.pieces.clone(), look.variants.clone());
        let token = self.ask(player, Asked::Become(look), now + ANSWER_WITHIN);
        (
            token,
            Order::Look(Become {
                model,
                pieces,
                variants,
                token,
            }),
        )
    }

    /// Order player `player`'s game back to the game's own character.
    pub(crate) fn clear(&mut self, player: u64, now: Instant) -> (u32, Order) {
        let token = self.ask(player, Asked::Clear, now + ANSWER_WITHIN);
        let order = Order::Look(Become {
            model: 0,
            pieces: Vec::new(),
            variants: Vec::new(),
            token,
        });
        (token, order)
    }

    /// Order player `player`'s game to show `look` (checked) at `position` facing `heading`
    /// (radians), to them alone, for `resource`; none removes the person shown.
    pub(crate) fn preview(
        &mut self,
        player: u64,
        resource: &str,
        look: Option<&Look>,
        position: [f32; 3],
        heading: f32,
        now: Instant,
    ) -> (u32, Order) {
        match look {
            Some(_) => self.previews.insert(player, resource.to_owned()),
            None => self.previews.remove(&player),
        };
        let token = self.ask(player, Asked::Preview, now + ANSWER_WITHIN);
        let shown = look.cloned().unwrap_or_default();
        let order = Order::LookPreview(LookPreview {
            model: shown.model,
            pieces: shown.pieces,
            variants: shown.variants,
            position,
            heading,
            token,
        });
        (token, order)
    }

    /// Player `player`'s game is in free roam in the server's world: the order to make their
    /// look, when they have one, and their spawn waits for its answer.
    pub(crate) fn entered(&mut self, player: u64, now: Instant) -> Option<Order> {
        let look = self.current.get(&player)?.clone();
        self.pending
            .retain(|_, pending| !(pending.player == player && pending.asked == Asked::Join));
        let token = self.ask(player, Asked::Join, now + JOIN_WAIT);
        Some(Order::Look(Become {
            model: look.model,
            pieces: look.pieces,
            variants: look.variants,
            token,
        }))
    }

    /// Every player's look, for a game whose push stream opened; none when nobody has one.
    pub(crate) fn everyone(&self) -> Option<Order> {
        if self.current.is_empty() {
            return None;
        }
        Some(drawn::order(
            self.current
                .iter()
                .map(|(player, look)| (*player, Some(look))),
        ))
    }

    /// Player `player`'s look, for every game: an empty entry for the game's own character.
    pub(crate) fn entry(&self, player: u64) -> Order {
        drawn::order(std::iter::once((player, self.current.get(&player))))
    }
}
