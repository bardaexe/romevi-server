// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Other clothes for somebody who is dressed already: another player's stand-in or a shared ped. The game
//! dresses a person well once. Taken off and put on again, most clothes are listed as worn and never drawn,
//! and the person stands there half naked. So another person is made out of sight in the new look
//! ([`Sitter`]), given the same weapon, and takes the place within one frame: where the old one is, as fast,
//! in the same seat, as healthy, seen or unseen as they were. Until then the old clothes stay on. While
//! the game has the old one's body in its hands nobody takes the place ([`super::moment`]).
//!
//! Whoever asks does so in every frame ([`step`]). Somebody made for a person no longer asked about (gone,
//! dead, back in the clothes they wear) goes the same frame.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::outfit::Source;
use romevi_session::Look;
use serde_json::{Value, json};

use super::Sitter;
use super::moment::{Moment, Turn, Waiting, moment};
use super::vitals::{self, Rounded, Vitals};
use crate::game::arming::{Armed, arm};
use crate::game::{Game, entity, local, motion, native, natives};

/// The people being made at once.
const MOST_MAKING: usize = 4;
/// The people here at once who are to take somebody's place, those who wait for the moment included.
const MOST_HERE: usize = 12;
/// How long the weapon is waited for: one the game never gives does not keep the clothes away.
const WEAPON_WITHIN: Duration = Duration::from_secs(2);
/// How far (metres) somebody waiting may be from the place they are to take: near it the game has the
/// clothes in the detail they are seen in.
const STAYS_WITHIN: f32 = 10.0;

/// Whose place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Whose {
    Player(u64),
    Ped(u32),
}

/// The person whose place is to be taken, and by whom.
pub(crate) struct Wish<'a> {
    pub(crate) whose: Whose,
    pub(crate) ped: u128,
    pub(crate) look: &'a Look,
    /// The weapon in their hand (0: none).
    pub(crate) weapon: u32,
    pub(crate) at: [f32; 3],
    /// A resource fastened them to something; whoever comes is fastened again.
    pub(crate) fastened: bool,
    /// Something of ROME VI's has them now (they carry somebody or are carried).
    pub(crate) held: bool,
}

/// How far it is.
pub(crate) enum Comes {
    /// The old one stays for now.
    NotYet,
    /// This game cannot make another one.
    Never,
    /// Now, with [`Successor::take_place`].
    Now(Successor),
}

/// Somebody dressed and armed, for the frame that puts them in the place.
#[must_use]
pub(crate) struct Successor {
    ped: u128,
    armed: Armed,
}

struct Coming {
    look: Look,
    sitter: Sitter,
    armed: Armed,
    /// Since when they are dressed.
    dressed: Option<Instant>,
    at: [f32; 3],
    waiting: Waiting,
    /// The frame they were last asked about in.
    frame: u64,
}

impl Coming {
    fn new(look: &Look, at: [f32; 3]) -> Self {
        Self {
            look: look.clone(),
            sitter: Sitter::dressed_as(look.clone(), Source::Successor),
            armed: Armed::Unarmed,
            dressed: None,
            at,
            waiting: Waiting::default(),
            frame: 0,
        }
    }
}

#[derive(Default)]
struct Successors {
    list: BTreeMap<Whose, Coming>,
    /// Those who took a place in the last few frames.
    arrived: Vec<Rounded>,
    frame: u64,
}

impl Successors {
    /// Whether one more may be made.
    fn room(&self) -> bool {
        let making = self.list.values().filter(|one| one.dressed.is_none());
        self.list.len() < MOST_HERE && making.count() < MOST_MAKING
    }

    /// Those nobody asked about in the last frame, taken out; then the next frame begins.
    fn unasked(&mut self) -> Vec<Coming> {
        let frame = self.frame;
        self.frame += 1;
        let gone: Vec<Whose> = (self.list.iter())
            .filter(|(_, one)| one.frame < frame)
            .map(|(whose, _)| *whose)
            .collect();
        (gone.iter())
            .filter_map(|whose| self.list.remove(whose))
            .collect()
    }
}

static SUCCESSORS: Mutex<Successors> = Mutex::new(Successors {
    list: BTreeMap::new(),
    arrived: Vec::new(),
    frame: 0,
});

fn successors() -> std::sync::MutexGuard<'static, Successors> {
    SUCCESSORS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// One frame of a person who is to wear another look.
pub(crate) fn step(game: &Game, wish: &Wish, now: Instant) -> Comes {
    let mut successors = successors();
    let another_look = |one: &Coming| one.look != *wish.look;
    if (successors.list.get(&wish.whose)).is_some_and(another_look) {
        successors.dismiss(game, wish.whose, now);
    }
    if !successors.list.contains_key(&wish.whose) {
        if !successors.room() || wish.moment(game) == Moment::Held {
            return Comes::NotYet;
        }
        let one = Coming::new(wish.look, wish.at);
        successors.list.insert(wish.whose, one);
    }
    let frame = successors.frame;
    let Some(one) = successors.list.get_mut(&wish.whose) else {
        return Comes::NotYet;
    };
    one.frame = frame;
    one.sitter.step(game, wish.at, now);
    if one.sitter.failed() {
        successors.dismiss(game, wish.whose, now);
        return Comes::Never;
    }
    let Some(ped) = one.sitter.ready() else {
        return Comes::NotYet;
    };
    one.stay_near(game, ped, wish.at);
    vitals::prepare(game, &entity(ped), &entity(wish.ped));
    if !one.armed(game, ped, wish.weapon, now) {
        return Comes::NotYet;
    }
    match one.waiting.turn(wish.moment(game), now) {
        Turn::Wait => Comes::NotYet,
        Turn::Leave => {
            successors.dismiss(game, wish.whose, now);
            Comes::NotYet
        }
        Turn::Now => {
            let armed = std::mem::take(&mut one.armed);
            successors.list.remove(&wish.whose);
            Comes::Now(Successor { ped, armed })
        }
    }
}

impl Wish<'_> {
    fn moment(&self, game: &Game) -> Moment {
        if self.held {
            return Moment::Held;
        }
        moment(game, &entity(self.ped), self.fastened)
    }
}

impl Coming {
    /// Whoever waits for somebody on the move goes along.
    fn stay_near(&mut self, game: &Game, ped: u128, at: [f32; 3]) {
        if motion::distance(self.at, at) > STAYS_WITHIN {
            self.at = at;
            motion::put(game, &entity(ped), at, 0.0);
        }
    }

    /// Whether `ped` holds `weapon`, given to them now if not, or has been without it for too long.
    fn armed(&mut self, game: &Game, ped: u128, weapon: u32, now: Instant) -> bool {
        arm(game, ped, weapon, &mut self.armed, &mut 0);
        let since = *self.dressed.get_or_insert(now);
        self.armed.holds(ped, weapon) || now.saturating_duration_since(since) >= WEAPON_WITHIN
    }
}

impl Successors {
    fn dismiss(&mut self, game: &Game, whose: Whose, now: Instant) {
        if let Some(one) = self.list.remove(&whose) {
            one.sitter.leave(game, now);
        }
    }
}

/// How somebody is, for whoever comes after them.
struct Left {
    seat: Option<(Value, i8)>,
    at: Option<([f32; 3], f32)>,
    velocity: Option<[f32; 3]>,
    vitals: Option<Vitals>,
    frozen: bool,
    seen: bool,
}

impl Left {
    fn read(game: &Game, ped: &Value) -> Self {
        let of = std::slice::from_ref(ped);
        let at = game.vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(false)]);
        let heading = game.float(native!("GET_ENTITY_HEADING"), of);
        Self {
            seat: local::seat(game, ped),
            at: at.zip(heading),
            velocity: game.vector(
                native!("GET_ENTITY_SPEED_VECTOR"),
                &[ped.clone(), json!(false)],
            ),
            vitals: vitals::read(game, ped),
            frozen: game.bool(native!("_IS_ENTITY_FROZEN"), of),
            seen: game.bool(native!("IS_ENTITY_VISIBLE"), of),
        }
    }

    /// `ped` is now what the other was; the other is gone, so the seat is free.
    fn give(self, game: &Game, ped: &Value) {
        let set = |name, value: Value| game.run(name, &[ped.clone(), value]);
        set(native!("FREEZE_ENTITY_POSITION"), json!(false));
        game.run(
            native!("SET_ENTITY_COLLISION"),
            &[ped.clone(), json!(true), json!(true), json!(true)],
        );
        if let Some((vehicle, seat)) = self.seat {
            game.run(
                native!("SET_PED_INTO_VEHICLE"),
                &[ped.clone(), vehicle, json!(seat)],
            );
        } else {
            if let Some((at, heading)) = self.at {
                motion::put(game, ped, at, heading);
            }
            if let Some(velocity) = self.velocity {
                set(native!("SET_ENTITY_VELOCITY"), motion::vector(velocity));
            }
        }
        if let Some(vitals) = self.vitals {
            vitals::give(game, ped, vitals);
        }
        set(native!("FREEZE_ENTITY_POSITION"), json!(self.frozen));
        set(native!("SET_ENTITY_VISIBLE"), json!(self.seen));
        if self.seen {
            game.run(native!("RESET_ENTITY_ALPHA"), std::slice::from_ref(ped));
        }
    }
}

impl Successor {
    /// They stand, walk or sit where `old` did, and `old` goes. Who they are now, and their weapon. What
    /// else the old one was given (their group, task, whether they can be hurt) is given by whoever asked.
    pub(crate) fn take_place(self, game: &Game, old: u128, now: Instant) -> (u128, Armed) {
        let left = Left::read(game, &entity(old));
        super::leftovers::retire(game, old, now);
        if let Some(vitals) = left.vitals {
            (successors().arrived).push(Rounded::new(self.ped, vitals));
        }
        left.give(game, &entity(self.ped));
        natives::moved(old, self.ped);
        tracing::info!("look: {:032X} takes the place of {old:032X}", self.ped);
        (self.ped, self.armed)
    }
}

/// Once a frame, after everybody was asked about.
pub(super) fn tick(game: &Game, now: Instant) {
    let unasked = {
        let mut successors = successors();
        successors.arrived.retain_mut(|one| one.step(game));
        successors.unasked()
    };
    for one in unasked {
        one.sitter.leave(game, now);
    }
}

/// The health to tell the server of `ped`, whom the game reads `health` for ([`Rounded::told`]).
pub(crate) fn health_told(ped: u128, health: f32) -> f32 {
    let successors = successors();
    let told = successors
        .arrived
        .iter()
        .find_map(|one| one.told(ped, health));
    told.unwrap_or(health)
}

/// The server is left: all of them go.
pub(super) fn leave(game: &Game, now: Instant) {
    let Successors { list, .. } = std::mem::take(&mut *successors());
    for (_, one) in list {
        one.sitter.leave(game, now);
    }
}

/// Whether anybody is being made, or waits.
pub(super) fn holds() -> bool {
    let successors = successors();
    !successors.list.is_empty() || !successors.arrived.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(successors: &mut Successors, whose: Whose) {
        let frame = successors.frame;
        let look = Look::new(1, vec![2]);
        let one = (successors.list.entry(whose)).or_insert_with(|| Coming::new(&look, [0.0; 3]));
        one.frame = frame;
    }

    #[test]
    fn whoever_was_made_for_somebody_no_longer_asked_about_goes() {
        let mut successors = Successors::default();
        let (stays, leaves) = (Whose::Player(1), Whose::Ped(2));
        asked(&mut successors, stays);
        asked(&mut successors, leaves);
        assert!(successors.unasked().is_empty());
        asked(&mut successors, stays);
        assert_eq!(successors.unasked().len(), 1);
        assert!(successors.list.contains_key(&stays));
        assert_eq!(successors.unasked().len(), 1);
        assert!(successors.list.is_empty());
    }

    #[test]
    fn a_crowd_is_dressed_a_few_at_a_time() {
        let mut successors = Successors::default();
        let now = Instant::now();
        let mut coming = 0;
        while successors.room() {
            coming += 1;
            asked(&mut successors, Whose::Ped(coming));
        }
        assert_eq!(coming as usize, MOST_MAKING);
        // Those who are dressed and wait make room, up to a limit.
        while (successors.list.len()) < MOST_HERE {
            for one in successors.list.values_mut() {
                one.dressed = Some(now);
            }
            assert!(successors.room());
            coming += 1;
            asked(&mut successors, Whose::Ped(coming));
        }
        for one in successors.list.values_mut() {
            one.dressed = Some(now);
        }
        assert!(!successors.room());
    }
}
