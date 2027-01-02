// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Changing the player's own person in place: a look of the model and height the player is made
//! in, with other pieces, is put on them as they stand, the way the preview person changes
//! ([`super::change`]): only the categories of the pieces that go come off, only what is new (or
//! came off with them) goes on. No new person is made and the player is not moved, so it is not a
//! change of their ped and waits for no other. Anything else (another model, a height, the same
//! look, a piece whose category never comes off, a look not known) makes a new person.

use romevi_game::outfit::{Source, comes_off};

use super::change::{change_of, recoloured};
use super::orders::{Wanted, answer_made};
use super::own::{NO_TOKEN, bare, guid};
use crate::game::dress::{Dressed, worn};
use crate::game::{Game, every_style};

/// What an order for the player's own look does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// The same model and height, other pieces: changed on the player as they stand.
    InPlace,
    /// A new person is made and the player moved into it.
    Make,
}

/// The plan for `wanted` when `made` is the look the player was made (none: nothing made yet),
/// `known` whether what they wear is that look, `player_is_made` whether they are its person.
pub(crate) fn plan(
    made: Option<&Wanted>,
    known: bool,
    player_is_made: bool,
    wanted: &Wanted,
) -> Plan {
    let Some(made) = made.filter(|_| known && player_is_made) else {
        return Plan::Make;
    };
    let same_body = wanted.model != 0 && made.model == wanted.model && made.height == wanted.height;
    let other_pieces = made.pieces != wanted.pieces || made.variants != wanted.variants;
    if same_body && other_pieces {
        Plan::InPlace
    } else {
        Plan::Make
    }
}

/// What comes after a change in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum After {
    /// It took: the order is made; a newer order waiting is carried out next.
    Made,
    /// It did not take, and no newer order waits: the same order is made anew.
    MakeAnew,
    /// It did not take and a newer order waits: this one is not made, the newer goes next.
    GiveWay,
}

/// The step after a change in place that `took` (or not), `newer` an order waiting.
pub(crate) fn after_change(took: bool, newer: bool) -> After {
    match (took, newer) {
        (true, _) => After::Made,
        (false, false) => After::MakeAnew,
        (false, true) => After::GiveWay,
    }
}

/// Start changing the player's `ped`, drawn in `made`, to `wanted`; false when it cannot be made
/// in place (what it wears cannot be read, or a piece to take off never comes off).
pub(super) fn begin(game: &Game, ped: u128, made: &Wanted, wanted: &Wanted) -> bool {
    let change = worn(game, ped).and_then(|worn| {
        change_of(
            &worn,
            &made.pieces,
            &wanted.pieces,
            &recoloured(made, wanted),
            comes_off,
        )
    });
    let Some(change) = change else {
        return false;
    };
    tracing::info!(
        "look: changing the player in place: {} pieces off, {} on (order {})",
        change.gone.len(),
        change.put.len(),
        wanted.token
    );
    every_style::change(ped, wanted.model, &wanted.pieces, change, Source::Own);
    crate::game::dress::colour(ped, &wanted.variants);
    true
}

/// Where a change in place is.
pub(super) enum Step {
    Busy,
    /// Dressed in the look, with at least one of its pieces on.
    Done(Dressed),
    /// Not dressed to the end, or bare: the change did not take.
    Failed,
}

/// Whether `ped` is in the game and the player's ped.
pub(super) fn is_player(game: &Game, ped: u128) -> bool {
    game.valid(ped) && game.ped().as_ref().and_then(guid) == Some(ped)
}

/// One frame of the change of the player's `ped` to `wanted`.
pub(super) fn step(game: &Game, ped: u128, wanted: &Wanted) -> Step {
    if !is_player(game, ped) {
        tracing::info!(
            "look: the player is not the person being changed any more (order {})",
            wanted.token
        );
        return Step::Failed;
    }
    match every_style::take(ped) {
        Some(dressed) if dressed.done && !bare(&wanted.pieces, &dressed.missing) => {
            Step::Done(dressed)
        }
        Some(_) => Step::Failed,
        None if every_style::busy(ped) => Step::Busy,
        // Dropped without a result (the session was cleared).
        None => Step::Failed,
    }
}

/// The player wears `wanted` now, changed in place: it is the look `made` from now, and the
/// server hears.
pub(super) fn took(made: Option<&mut Wanted>, wanted: Wanted, dressed: &Dressed) {
    tracing::info!(
        "look: the player changed in place (order {}, {} pieces missing)",
        wanted.token,
        dressed.missing.len()
    );
    let token = wanted.token;
    if let Some(made) = made {
        *made = wanted;
    }
    if token != NO_TOKEN {
        answer_made(token, dressed.told(), false);
    }
}
