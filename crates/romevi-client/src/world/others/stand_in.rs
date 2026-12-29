// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A stand-in, the list of them, and what is done to one: made the framework's own, killed,
//! removed, made again.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Instant;

use romevi_session::PlayerId;
use serde_json::{Value, json};

use super::acts::Acting;
use crate::game::arming::Armed;
use crate::game::limp::{self, Death};
use crate::game::making::Body;
use crate::game::motion::Kept;
use crate::game::native;
use crate::game::settling::Settling;
use crate::game::{Game, entity};
use crate::platform::recycle::Ownership;
use crate::world::look::worn::Worn;
use crate::world::registry;

/// Frames a stand-in whose ped (or car) left the game rests before it is made again: a ped the
/// game keeps removing is not made every frame.
pub(super) const REMAKE_FRAMES: u32 = 30;

/// The relationship group of the other players' stand-ins (the name's hash). In the group its model
/// starts in, a stand-in may be one the player's own group likes, and the game fires at no friend:
/// the sight shows the "no shooting" sign, and the trigger does nothing (seen on 2026-12-25 with
/// the story's own player as model).
const OTHER_PLAYERS: &str = "romevi_other_players";
/// The game's own group of the local player, kept by `frame::player_group`.
const LOCAL_PLAYER: &str = "PLAYER";
/// How they and the local player's group stand to each other: neither friends nor enemies, the
/// game's number for neutral.
const NEUTRAL: i32 = 3;

pub(super) struct StandIn {
    /// The model it is made with: its player's, or the story player's; 0 while it waits for a
    /// sample that names one ([`first_model`]).
    pub(super) model: u64,
    /// Frames it waited for its player's model.
    pub(super) waited: u32,
    /// Which making of its player's stand-in this is (1 for the first), for the log.
    pub(super) making: u32,
    pub(super) ped: Body,
    /// The copy of the vehicle this stand-in drives.
    pub(super) car: Option<(u64, Body)>,
    /// What is kept to move it from frame to frame ([`crate::game::motion`]).
    pub(super) tasked: Option<Kept>,
    /// What it acts out of its player's flags ([`super::acts`]).
    pub(super) acting: Acting,
    /// Its player's weapon, given to its ped or being given.
    pub(super) armed: Armed,
    /// The vehicle and seat it was put in.
    pub(super) seated: Option<(u128, i8)>,
    /// Made the framework's own ([`own`]).
    pub(super) owned: bool,
    /// Shown dead, on the server's order or its player's state.
    pub(super) dead: bool,
    /// When its player died, as far as this game knows.
    pub(super) death: Death,
    /// Put where its player is once made ([`put`]).
    pub(super) placed: bool,
    /// The copy of its vehicle was a live entity of the game on some frame (as `seen_valid`).
    pub(super) car_valid: bool,
    /// Its ped was a live entity of the game on some frame since it was made: only then is a
    /// ped that is not one any more gone (one never seen live keeps its value, which the check
    /// line reports).
    pub(super) seen_valid: bool,
    /// Where its player is (the pose's place), for the streets: nothing near what is being made
    /// is swept ([`making`]).
    pub(super) place: [f32; 3],
    /// Another model its player has, asked for (and held), and the frames it has been asked for.
    pub(super) asking: Option<(crate::game::model_hold::ModelHold, u32)>,
    /// A model that did not load in time, and the frames before it is asked for again.
    pub(super) refused: Option<(u64, u32)>,
    /// When its ped was made, and when its check line was last written.
    pub(super) live_since: Option<Instant>,
    pub(super) checked: Option<Instant>,
    /// What it was last told, for the check line.
    pub(super) told: &'static str,
    /// Where the game had its ped this frame (on foot), and whether it was put where its
    /// player is because it was too far: for the flight recorder.
    pub(super) actual: Option<[f32; 3]>,
    /// The way the game had it facing then (radians).
    pub(super) facing: Option<f32>,
    pub(super) snapped: bool,
    /// The phone state it holds (none: no phone), and when that last changed
    /// (`super::phone`).
    pub(super) phone: Option<i32>,
    pub(super) phone_at: Option<Instant>,
    /// The phone model it was given last (`super::phone`).
    pub(super) phone_model: u64,
    /// The look it was dressed in (`super::change`).
    pub(super) worn: Worn,
    /// Its ped's wait before it may be shown dead (`crate::game::settling`).
    pub(super) settling: Settling,
    /// The sit it plays of its player's (`super::sit`).
    pub(super) sitting: super::sit::Sitting,
    /// Its wait while the game has it getting up or falling (`super::waits`).
    pub(super) waiting: super::waits::Waiting,
}

impl StandIn {
    pub(super) fn new(making: u32) -> Self {
        Self {
            model: 0,
            waited: 0,
            making,
            ped: Body::Resting(0),
            car: None,
            tasked: None,
            acting: Acting::default(),
            armed: Armed::Unarmed,
            seated: None,
            owned: false,
            dead: false,
            death: Death::default(),
            placed: false,
            car_valid: false,
            seen_valid: false,
            place: [0.0; 3],
            asking: None,
            refused: None,
            live_since: None,
            checked: None,
            told: "nothing",
            actual: None,
            facing: None,
            snapped: false,
            phone: None,
            phone_at: None,
            phone_model: 0,
            worn: None,
            settling: Settling::default(),
            sitting: super::sit::Sitting::default(),
            waiting: super::waits::Waiting::default(),
        }
    }

    /// Its name in the log: each making has its own, so each is told.
    pub(super) fn name(&self, player: PlayerId) -> String {
        format!(
            "stand-in of player {} (making {})",
            player.get(),
            self.making
        )
    }
}

/// The stand-ins, and how many times each player's was made (kept when one is removed, so a
/// stand-in made again when its player comes back into range has a new making number).
pub(super) struct StandIns {
    pub(super) list: BTreeMap<PlayerId, StandIn>,
    pub(super) made: BTreeMap<PlayerId, u32>,
    /// Under which framework script thread the stand-ins were made its own ([`own_again`]).
    pub(super) ownership: Ownership,
}

pub(super) static STAND_INS: Mutex<StandIns> = Mutex::new(StandIns {
    list: BTreeMap::new(),
    made: BTreeMap::new(),
    ownership: Ownership::new(),
});

/// The game ended the framework's script thread, and what the thread made its own went with it:
/// each stand-in and the car it drives are made the new thread's own again ([`own`], and its
/// seat taken again).
pub(super) fn own_again(stand_ins: &mut StandIns) {
    if !stand_ins.ownership.renewed() {
        return;
    }
    for stand_in in stand_ins.list.values_mut() {
        stand_in.owned = false;
        stand_in.seated = None;
    }
}

/// This feature's entries in the registry: each stand-in's ped, and its place while its ped or
/// car is being made (the game may have an entity there that is not the framework's yet, and the
/// streets leave what is near it alone).
pub(super) fn publish(stand_ins: &StandIns) {
    let entries = stand_ins
        .list
        .iter()
        .map(|(player, stand_in)| {
            let making =
                stand_in.ped.making() || stand_in.car.as_ref().is_some_and(|(_, car)| car.making());
            let entry = registry::Entry {
                live: stand_in.ped.live(),
                simulating: false,
                making: making.then_some(stand_in.place),
            };
            (*player, entry)
        })
        .collect();
    registry::write_stand_ins(entries);
}

/// The server says `player` died: their stand-in dies in this game (`killer`: the killer's
/// stand-in, or null).
pub(crate) fn kill(game: &Game, player: PlayerId, killer: &Value) {
    let Ok(mut stand_ins) = STAND_INS.lock() else {
        return;
    };
    if let Some(stand_in) = stand_ins.list.get_mut(&player) {
        die(game, stand_in, killer);
    }
}

pub(super) fn die(game: &Game, stand_in: &mut StandIn, killer: &Value) {
    let Some(guid) = stand_in.ped.live() else {
        return;
    };
    if stand_in.dead {
        return;
    }
    stand_in.dead = true;
    let ped = entity(guid);
    game.run(
        native!("SET_ENTITY_INVINCIBLE"),
        &[ped.clone(), json!(false)],
    );
    game.run(
        native!("SET_ENTITY_HEALTH"),
        &[ped, json!(0), killer.clone(), json!(false), json!(false)],
    );
}

pub(super) fn remove(game: &Game, stand_in: StandIn) {
    for body in [Some(stand_in.ped), stand_in.car.map(|(_, car)| car)]
        .into_iter()
        .flatten()
    {
        give_up(game, body);
    }
}

/// A stand-in's ped or car goes, also when the game is still creating it. Its value, when it was
/// there.
pub(super) fn give_up(game: &Game, body: Body) -> Option<u128> {
    let live = body.live();
    match live {
        Some(guid) => game.delete(guid),
        None => crate::game::dropped::dropped(body),
    }
    live
}

/// Make a stand-in the framework's own, out of the game's hands.
pub(super) fn own(game: &Game, ped: &Value) {
    game.run(
        native!("SET_ENTITY_AS_MISSION_ENTITY"),
        &[ped.clone(), json!(true), json!(true)],
    );
    game.run(
        native!("SET_BLOCKING_OF_NON_TEMPORARY_EVENTS"),
        &[ped.clone(), json!(true)],
    );
    game.run(native!("SET_PED_KEEP_TASK"), &[ped.clone(), json!(true)]);
    game.run(native!("SET_PED_CAN_RAGDOLL"), &[ped.clone(), json!(false)]);
    limp::hold_on(game, ped, true);
    game.run(
        native!("SET_ENTITY_INVINCIBLE"),
        &[ped.clone(), json!(true)],
    );
    stranger(game, ped);
    // Shown, whatever the creation left it as (harmless when it was).
    game.run(native!("SET_ENTITY_VISIBLE"), &[ped.clone(), json!(true)]);
    game.run(native!("RESET_ENTITY_ALPHA"), std::slice::from_ref(ped));
    crate::game::ped_flags::free(game, ped);
}

/// A stand-in the player can shoot at, and that its game holds for nobody's friend.
fn stranger(game: &Game, ped: &Value) {
    let group = json!(romevi_natives::joaat(OTHER_PLAYERS));
    let player = json!(romevi_natives::joaat(LOCAL_PLAYER));
    // It adds or finds: a group already there is kept.
    game.run(
        native!("ADD_RELATIONSHIP_GROUP"),
        std::slice::from_ref(&group),
    );
    for (from, to) in [(&group, &player), (&player, &group)] {
        game.run(
            native!("SET_RELATIONSHIP_BETWEEN_GROUPS"),
            &[json!(NEUTRAL), from.clone(), to.clone()],
        );
    }
    game.run(
        native!("SET_PED_RELATIONSHIP_GROUP_HASH"),
        &[ped.clone(), group],
    );
}

/// The number of `player`'s next making.
pub(super) fn next_making(made: &mut BTreeMap<PlayerId, u32>, player: PlayerId) -> u32 {
    let made = made.entry(player).or_default();
    *made = made.saturating_add(1);
    *made
}

/// A stand-in made again, as making `making`, from `ped` (loading, or resting first): all it
/// knew of its last ped is forgotten. The car it drove, to give up.
pub(super) fn restart(stand_in: &mut StandIn, ped: Body, making: u32) -> Option<Body> {
    stand_in.ped = ped;
    stand_in.making = making;
    stand_in.owned = false;
    stand_in.dead = false;
    stand_in.death = Death::default();
    stand_in.tasked = None;
    stand_in.seated = None;
    stand_in.acting = Acting::default();
    stand_in.armed = Armed::Unarmed;
    stand_in.placed = false;
    stand_in.seen_valid = false;
    stand_in.car_valid = false;
    stand_in.asking = None;
    stand_in.live_since = None;
    stand_in.checked = None;
    stand_in.told = "nothing";
    stand_in.phone = None;
    stand_in.phone_at = None;
    stand_in.sitting = super::sit::Sitting::default();
    stand_in.waiting = super::waits::Waiting::default();
    stand_in.car.take().map(|(_, car)| car)
}

/// A stand-in that no longer drives gives its copy up.
pub(super) fn leave_car(game: &Game, stand_in: &mut StandIn) {
    if let Some((_, car)) = stand_in.car.take()
        && let Some(guid) = give_up(game, car)
        && stand_in.seated.is_some_and(|(seated, _)| seated == guid)
    {
        stand_in.seated = None;
    }
    stand_in.car_valid = false;
}
