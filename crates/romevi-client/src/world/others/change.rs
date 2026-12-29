// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A stand-in in its player's look. One that wears another look keeps it until somebody in the new one can
//! take its place (`crate::world::look::successor`): then they are the stand-in, in the same seat, with the
//! same weapon, and go on with what it did.

use std::time::Instant;

use romevi_session::{PlayerId, Transform};

use super::acts::Acting;
use super::look;
use super::stand_in::{StandIn, own};
use crate::game::making::Body;
use crate::game::settling::Settling;
use crate::game::{Game, entity};
use crate::world::animations;
use crate::world::look::successor::{self, Comes, Successor, Whose, Wish};
use crate::world::look::worn;
use crate::world::registry;

/// Live stand-in `guid` of the player `id`, dressed: the stand-in from now on.
pub(super) fn dressed(
    game: &Game,
    stand_in: &mut StandIn,
    (id, pose): (PlayerId, &Transform),
    guid: u128,
    now: Instant,
) -> u128 {
    let name = || format!("stand-in of player {}", id.get());
    let who = (guid, stand_in.model);
    let Some(look) = worn::wear(&name, who, &mut stand_in.worn, look::of(id).as_ref()) else {
        return guid;
    };
    let wish = Wish {
        whose: Whose::Player(id.get()),
        ped: guid,
        look: &look,
        weapon: pose.combat().map_or(0, |combat| combat.weapon),
        at: pose.position(),
        fastened: registry::fastened(id),
        held: super::carry::has_part(id),
    };
    match successor::step(game, &wish, now) {
        Comes::NotYet => guid,
        Comes::Never => {
            worn::put_on(&name, guid, look, &mut stand_in.worn);
            guid
        }
        Comes::Now(successor) => {
            let animation = animations::going_on(game, id, guid);
            let new = taken_over(game, stand_in, guid, successor, now);
            stand_in.worn = worn::made_in(new, look);
            if let Some(animation) = animation {
                animation.play_on(game, new);
            }
            new
        }
    }
}

/// `successor` is the stand-in instead of `guid`. What it did out of its player's flags, its phone and its
/// walk begin again on the new body in this frame.
fn taken_over(
    game: &Game,
    stand_in: &mut StandIn,
    guid: u128,
    successor: Successor,
    now: Instant,
) -> u128 {
    let (new, armed) = successor.take_place(game, guid, now);
    stand_in.ped = Body::Live(new);
    stand_in.armed = armed;
    stand_in.settling = Settling::settled(new, now);
    stand_in.acting = Acting::default();
    stand_in.tasked = None;
    stand_in.sitting = Default::default();
    stand_in.waiting = Default::default();
    (stand_in.phone, stand_in.phone_at) = (None, None);
    own(game, &entity(new));
    new
}
