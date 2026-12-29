// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The stand-ins' frame: those no longer listed go, each listed player's is made, kept in the
//! game and moved after its player.

use std::collections::BTreeMap;
use std::time::Instant;

use romevi_session::{DRIVER, PlayerId, Transform, action};
use serde_json::Value;

use super::acts::{self, SHOTS_PER_FRAME};
use super::check::{check, check_due};
use super::follow::follow;
use super::model::{first_model, follow_model};
use super::perform::{Round, act};
use super::stand_in::{
    REMAKE_FRAMES, STAND_INS, StandIn, StandIns, die, give_up, leave_car, next_making, own,
    publish, remove, restart,
};
use super::waits::{Posture, WaitKind, lie_limp, posture, wait};
use crate::game::census::Population;
use crate::game::making::{Body, Told, first, step};
use crate::game::native;
use crate::game::{Game, entity};
use crate::platform::recorder::{self, Sample, Track};
use crate::world::registry;

/// What a frame knows besides the poses, for the stand-ins' check lines: the census taken this
/// frame (if one was), where this player is, how old a player's newest sample is (milliseconds,
/// as the server's clock goes), that clock now, the server's time of the state a player is shown in
/// (both in its milliseconds), and the time now.
pub(crate) struct Seen<'a> {
    pub population: Option<&'a Population>,
    pub me: Option<[f32; 3]>,
    pub age: &'a dyn Fn(PlayerId) -> Option<f64>,
    pub clock: Option<u32>,
    pub sampled: &'a dyn Fn(PlayerId) -> Option<u32>,
    pub now: Instant,
}

/// A live stand-in's ped, by whether its value names a live entity now (`valid`) and did on
/// an earlier frame (`seen_valid`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Presence {
    There,
    /// It was, and is not: something removed it.
    Gone,
    /// Never seen: its value may not be one natives take (the check line says), so it is not
    /// made again (a new one would be the same).
    NeverThere,
}

pub(super) fn presence(seen_valid: bool, valid: bool) -> Presence {
    match (valid, seen_valid) {
        (true, _) => Presence::There,
        (false, true) => Presence::Gone,
        (false, false) => Presence::NeverThere,
    }
}

/// The makings of a stand-in told every time; after these, each time the count doubles.
const TOLD_FIRST: u32 = 4;

/// Whether the `made`th making of a stand-in that keeps leaving the game is told: the first
/// few, then each time the count doubles.
pub(super) fn worth_telling(made: u32) -> bool {
    made <= TOLD_FIRST || made.is_power_of_two()
}

/// Once a frame: the stand-ins of `players` (interpolated), and none for anyone else. With
/// `shown` false (not in the server's world) there are none. The registry has the stand-ins
/// afterwards.
pub(crate) fn tick(game: &Game, shown: bool, players: &[(PlayerId, Transform)], seen: &Seen) {
    advance(game, shown, players, seen);
    if let Ok(stand_ins) = STAND_INS.lock() {
        publish(&stand_ins);
        // Remote cars pass remote walkers where they are drawn now.
        super::crossings::tick(game, &stand_ins.list, players);
    }
    // Resources' animations on the players' peds, this one's and the stand-ins just published.
    crate::world::animations::tick(game);
}

/// The frame's work of [`tick`], in its steps.
fn advance(game: &Game, shown: bool, players: &[(PlayerId, Transform)], seen: &Seen) {
    let Ok(mut guard) = STAND_INS.lock() else {
        return;
    };
    super::stand_in::own_again(&mut guard);
    let StandIns { list, made, .. } = &mut *guard;
    remove_gone(game, list, shown, players);
    if !shown {
        return;
    }
    let copies = drivers_copies(list, players);
    let mut round = Round {
        starts: 0,
        gives: 0,
        shots: SHOTS_PER_FRAME,
        targets: targets(game, list, players, seen.me),
        me: seen.me,
    };
    for player in players {
        show(game, list, made, player, seen, &copies, &mut round);
    }
}

/// What a swing may reach this frame: every live stand-in where its player is, and the local
/// player.
fn targets(
    game: &Game,
    list: &BTreeMap<PlayerId, StandIn>,
    players: &[(PlayerId, Transform)],
    me: Option<[f32; 3]>,
) -> Vec<(u128, [f32; 3])> {
    let mut targets: Vec<(u128, [f32; 3])> = players
        .iter()
        .filter_map(|(id, pose)| Some((list.get(id)?.ped.live()?, pose.position())))
        .collect();
    let local = game
        .ped()
        .and_then(|ped| u128::from_str_radix(ped.as_str()?, 16).ok());
    if let Some((guid, at)) = local.zip(me) {
        targets.push((guid, at));
    }
    targets
}

/// The stand-ins of the players no longer listed go; with `shown` false, every one.
fn remove_gone(
    game: &Game,
    list: &mut BTreeMap<PlayerId, StandIn>,
    shown: bool,
    players: &[(PlayerId, Transform)],
) {
    let gone: Vec<PlayerId> = list
        .keys()
        .filter(|id| !shown || !players.iter().any(|(player, _)| player == *id))
        .copied()
        .collect();
    for id in gone {
        if let Some(stand_in) = list.remove(&id) {
            tracing::info!(
                "{}: removed ({})",
                stand_in.name(id),
                if shown {
                    "no longer in the server's view"
                } else {
                    "not in the server's world"
                }
            );
            remove(game, stand_in);
        }
    }
}

/// The drivers' copies, for passengers: where each copy should be.
fn drivers_copies(
    list: &BTreeMap<PlayerId, StandIn>,
    players: &[(PlayerId, Transform)],
) -> Vec<(u128, [f32; 3])> {
    players
        .iter()
        .filter_map(|(id, pose)| {
            let ride = pose.ride().filter(|ride| ride.seat == DRIVER)?;
            let (_, car) = list.get(id)?.car.as_ref()?;
            Some((car.live()?, ride.position))
        })
        .collect()
}

/// A player's stand-in this frame (`player`: their id and pose): made, kept in the game, made
/// again when it has to be, and moved after its player.
fn show(
    game: &Game,
    list: &mut BTreeMap<PlayerId, StandIn>,
    made: &mut BTreeMap<PlayerId, u32>,
    player: &(PlayerId, Transform),
    seen: &Seen,
    copies: &[(u128, [f32; 3])],
    round: &mut Round,
) {
    let (id, pose) = (player.0, &player.1);
    let stand_in = match list.entry(id) {
        std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert(StandIn::new(next_making(made, id)))
        }
    };
    let Some((guid, name)) = make(game, stand_in, id, pose, &mut round.starts) else {
        return;
    };
    if !kept(game, stand_in, made, id, guid, &name, seen)
        || renewed(game, stand_in, made, player, guid, seen, &name)
    {
        return;
    }
    let ped = entity(guid);
    if !stand_in.owned {
        own(game, &ped);
        stand_in.owned = true;
    }
    if redressed(game, stand_in, made, id, guid) {
        return;
    }
    if let Some(live_since) = stand_in.live_since
        && check_due(live_since, stand_in.checked, seen.now)
    {
        stand_in.checked = Some(seen.now);
        check(game, id, stand_in, guid, pose, seen);
    }
    let rider = registry::rider(id);
    super::phone::hold(game, stand_in, id, &ped, pose, rider.is_some(), seen.now);
    // Carried: the game's carry holds it on its carrier (`super::carry`); nothing moves it.
    if super::carry::carried(id) {
        held_still(stand_in, "be carried");
    } else if let Some(seated) = rider {
        leave_car(game, stand_in);
        stand_in.seated = Some(seated);
        held_still(stand_in, "sit in a shared vehicle");
        act_seated(game, stand_in, (&name, guid), pose, round, seen);
    } else if super::sit::sit(game, &mut stand_in.sitting, (id, &ped), pose, seen.now) {
        // On its player's seat: the scenario holds it there; it is neither walked nor put.
        held_still(stand_in, "sit on its player's seat");
    } else {
        act_and_follow(
            game,
            stand_in,
            (id, &name, guid),
            &ped,
            pose,
            (copies, round),
            seen,
        );
    }
    record(id, stand_in, pose, seen);
}

/// A stand-in something else holds this frame (`told` says what): it is not moved after its
/// player, and no task of its following is kept.
fn held_still(stand_in: &mut StandIn, told: &'static str) {
    stand_in.tasked = None;
    stand_in.told = told;
    (stand_in.actual, stand_in.facing, stand_in.snapped) = (None, None, false);
}

/// A live stand-in out of any shared vehicle: what it acts out of its player's flags, then moved
/// after its player unless the game has it limp, what it is fastened to carries it, or it gets up
/// or falls. What the game says of its body is asked first, so that a body that lies or gets up
/// is given no act that would pull it out.
fn act_and_follow(
    game: &Game,
    stand_in: &mut StandIn,
    (id, name, guid): (PlayerId, &str, u128),
    ped: &Value,
    pose: &Transform,
    (copies, round): (&[(u128, [f32; 3])], &mut Round),
    seen: &Seen,
) {
    let body = posture(game, ped, stand_in.acting.ragdoll_allowed);
    let fastened = registry::fastened(id);
    let waited = (!body.limp && !fastened && pose.ride().is_none() && stand_in.placed)
        .then(|| {
            let held = acts::held(&stand_in.acting, pose, seen.now);
            wait(game, stand_in, ped, (pose, body), held, seen.now)
        })
        .flatten();
    let busy = body.limp || waited == Some(WaitKind::GetUp);
    let armed = (&mut stand_in.acting, &mut stand_in.armed);
    let held = act(game, (name, guid), armed, pose, round, (seen.now, busy));
    // Limp in the game: never moved, seated or put (the game crashes when its ragdoll is
    // ended that way while it is in use); it gets up by itself.
    if limp_after_acts(game, stand_in, ped, pose, body) {
        lie_limp(&mut stand_in.waiting, seen.now);
        held_still(stand_in, "lie limp");
    } else if fastened {
        // Fastened here ([`super::fastened`]): what it is attached to carries it.
        held_still(stand_in, "ride fastened");
    } else if let Some(kind) = waited {
        // Getting up or falling ([`super::waits`]): a walk task now would cut it.
        held_still(stand_in, kind.told());
    } else {
        follow(game, stand_in, ped, pose, copies, &mut round.starts, held);
    }
}

/// A live stand-in seated in a shared vehicle's copy: its shots drawn while its player sits there
/// (none while its player is still on the way in). It is never followed or held here.
fn act_seated(
    game: &Game,
    stand_in: &mut StandIn,
    (name, guid): (&str, u128),
    pose: &Transform,
    round: &mut Round,
    seen: &Seen,
) {
    if !pose.action().has(action::IN_VEHICLE) {
        return;
    }
    act(
        game,
        (name, guid),
        (&mut stand_in.acting, &mut stand_in.armed),
        pose,
        round,
        (seen.now, false),
    );
}

/// Whether the game has a stand-in limp after its acts: as its `body` said before them, or,
/// while its player is down, from the fall it may just have been given (asked again only then).
fn limp_after_acts(
    game: &Game,
    stand_in: &StandIn,
    ped: &Value,
    pose: &Transform,
    body: Posture,
) -> bool {
    body.limp
        || (stand_in.acting.ragdoll_allowed
            && pose.action().has(action::RAGDOLL)
            && game.bool(native!("IS_PED_RAGDOLL"), std::slice::from_ref(ped)))
}

/// Whether the stand-in's look changed so that its ped must be made again: then the old ped is
/// gone and the stand-in loads its model anew.
fn redressed(
    game: &Game,
    stand_in: &mut StandIn,
    made: &mut BTreeMap<PlayerId, u32>,
    id: PlayerId,
    guid: u128,
) -> bool {
    if !super::look::dress_stand_in(id.get(), guid, stand_in.model, &mut stand_in.worn) {
        return false;
    }
    game.delete(guid);
    let making = next_making(made, id);
    let model = stand_in.model;
    if let Some(car) = restart(stand_in, Body::loading(model), making) {
        give_up(game, car);
    }
    true
}

/// The flight recorder's sample of a stand-in this frame: where its player is drawn against
/// where the game had its ped, and what it was told.
fn record(id: PlayerId, stand_in: &StandIn, pose: &Transform, seen: &Seen) {
    let (now, age) = (seen.now, (seen.age)(id));
    recorder::record(
        Track::Player(id.get()),
        Sample {
            at: now,
            wanted: pose.position(),
            heading: pose.heading().to_degrees(),
            actual: stand_in.actual,
            facing: stand_in.facing.map(f32::to_degrees),
            age,
            told: stand_in.told,
            snapped: stand_in.snapped,
        },
    );
}

/// A stand-in's ped made with its player's model (`crate::game::making::step`): its entity and
/// its name in the log once it is live.
fn make(
    game: &Game,
    stand_in: &mut StandIn,
    id: PlayerId,
    pose: &Transform,
    starts: &mut usize,
) -> Option<(u128, String)> {
    stand_in.place = pose.position();
    // Its model: its player's, once a sample names it (the first pose is usually the
    // server's spawn pose, which names none).
    if stand_in.model == 0 {
        match first_model(pose.model(), stand_in.waited) {
            Some(model) => {
                stand_in.model = model;
                stand_in.ped = Body::loading(model);
            }
            None => {
                stand_in.waited += 1;
                return None;
            }
        }
    }
    let heading = pose.heading();
    if matches!(stand_in.ped, Body::Resting(0)) {
        stand_in.ped = Body::loading(stand_in.model);
    }
    let name = stand_in.name(id);
    step(
        game,
        &mut stand_in.ped,
        pose.position(),
        heading,
        false,
        starts,
        &|| name.clone(),
    );
    let guid = stand_in.ped.live()?;
    Some((guid, name))
}

/// Whether a live stand-in is still in the game. One gone from it (cleaned up, swept, removed
/// by anything) is made again after a short rest, with a new making number: false.
fn kept(
    game: &Game,
    stand_in: &mut StandIn,
    made: &mut BTreeMap<PlayerId, u32>,
    id: PlayerId,
    guid: u128,
    name: &str,
    seen: &Seen,
) -> bool {
    if stand_in.live_since.is_none() {
        stand_in.live_since = Some(seen.now);
    }
    match presence(stand_in.seen_valid, game.valid(guid)) {
        Presence::There => stand_in.seen_valid = true,
        Presence::Gone => {
            if worth_telling(stand_in.making) {
                tracing::warn!(
                    "stand-in of player {}: it is gone from the game (made {} times so far); \
                     making it again",
                    id.get(),
                    stand_in.making
                );
            }
            let making = next_making(made, id);
            if let Some(car) = restart(stand_in, Body::Resting(REMAKE_FRAMES), making) {
                give_up(game, car);
            }
            return false;
        }
        Presence::NeverThere => {
            if first(name, Told::Invalid) {
                tracing::warn!(
                    "{name}: its value {guid:032X} names no live entity of the game; the \
                     natives given it do nothing"
                );
            }
        }
    }
    true
}

/// Whether a live stand-in is done with for this frame because it dies, or is made again: dead
/// it lies there until its player is alive again, then a new one is made; when its player's
/// model changed (or is known now) it is made again with it once it is loaded, the old ped kept
/// until then. A stand-in made for a dead player dies once its ped may have its health written
/// (`crate::game::settling`), not on the frame it was made.
fn renewed(
    game: &Game,
    stand_in: &mut StandIn,
    made: &mut BTreeMap<PlayerId, u32>,
    player: &(PlayerId, Transform),
    guid: u128,
    seen: &Seen,
    name: &str,
) -> bool {
    let (id, pose) = (player.0, &player.1);
    let settled = stand_in.settling.due(guid, seen.now, stand_in.seen_valid);
    if pose.action().has(action::DEAD) {
        stand_in.death.shown((seen.sampled)(id));
        if settled {
            die(game, stand_in, &Value::Null);
        }
        return true;
    }
    if stand_in.dead {
        if !stand_in.death.over(seen.clock, (seen.sampled)(id)) {
            return true;
        }
        game.delete(guid);
        let making = next_making(made, id);
        let model = stand_in.model;
        if let Some(car) = restart(stand_in, Body::loading(model), making) {
            give_up(game, car);
        }
        return true;
    }
    if follow_model(game, stand_in, pose.model(), name) {
        game.delete(guid);
        let making = next_making(made, id);
        let model = stand_in.model;
        if let Some(car) = restart(stand_in, Body::loading(model), making) {
            give_up(game, car);
        }
        return true;
    }
    false
}
