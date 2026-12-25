// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Car alarms, this game's side (protocol 45): the server keeps whether a vehicle's alarm sounds
//! (`romevi_session::entity::VehicleDetail::alarm`), every game sounds its copy while it does,
//! and a game says when an alarm went off on its copy, or, simulating the car, ran out
//! (`vehicle.alarm`). The decisions alone, over [`Siren`] (the game's natives, `alarm_game`; the
//! tests give a fake). Two ways to sound it, chosen by [`MEANS`]:
//!
//! - [`Means::GameAlarm`]: the game's own alarm. A copy whose view turned on (or that is first
//!   seen on) and is silent is started; one whose view turned off and that sounds is stopped. A
//!   copy that begins to sound while its view is off, and not within [`SETTLE`] of this game's own
//!   start or stop, is said (`on`), again after [`REPORT_AGAIN`] while the views have not
//!   followed, at most [`CLAIM_TRIES`] times. The game that simulates the car says `off` when its
//!   copy falls silent with the view on, or never sounded within [`START_GRACE`] of this game's
//!   start (a model without an alarm). A copy that sounds on after a stop is left to run out: it
//!   is not said again.
//! - [`Means::HornAndHazards`]: none of the alarm's natives is called and nothing is read. While
//!   the view is on each game pulses the horn and the hazard lights of its copy on its own clock
//!   ([`pulsing`]): the copies through what they show (`super::lights`, [`shown_flags`]), the car
//!   this game simulates here; that game says `off` after [`PULSE_LASTS`]. Only resources start
//!   alarms this way.
//!
//! The alarm's natives (`IS_VEHICLE_ALARM_ACTIVATED`, `START_VEHICLE_ALARM`, `SET_VEHICLE_ALARM`)
//! are named from their hashes, not traced: what each does needs checking in the game, and the
//! checks decide [`MEANS`]. A copy made again starts over.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::{EntityId, status};
use romevi_session::packet::ToServer;

/// How this game sounds a car's alarm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Means {
    /// The game's own alarm, started, stopped and read with its natives.
    GameAlarm,
    /// The horn and the hazard lights, pulsed: nothing of the game's alarm is used.
    HornAndHazards,
}

/// How this build sounds alarms. The game's own alarm stays only while the in-game checks of the
/// alarm's natives pass (the read is true exactly while an alarm sounds, the start sounds a copy
/// nobody armed, the stop silences it, and no copy starts one by itself); otherwise this is
/// [`Means::HornAndHazards`].
pub(super) const MEANS: Means = Means::GameAlarm;

/// How often the copies' alarms are looked at.
pub(super) const ALARM_EVERY: Duration = Duration::from_millis(250);
/// After this game started or stopped a copy's alarm, a rise is not said for this long.
pub(super) const SETTLE: Duration = Duration::from_secs(1);
/// What this game said and the views do not have yet is said again after this.
pub(super) const REPORT_AGAIN: Duration = Duration::from_secs(2);
/// How often one rise or fall is said at most: the server may have refused it.
pub(super) const CLAIM_TRIES: u8 = 3;
/// A copy this game started that has not sounded after this has no alarm: the simulating game
/// says it ended.
pub(super) const START_GRACE: Duration = Duration::from_secs(2);
/// The horn and hazards' pulse: on for [`PULSE_ON`] of every [`PULSE_PERIOD`].
pub(super) const PULSE_PERIOD: Duration = Duration::from_millis(900);
pub(super) const PULSE_ON: Duration = Duration::from_millis(450);
/// How long a pulsed alarm lasts before the simulating game says it ended.
pub(super) const PULSE_LASTS: Duration = Duration::from_secs(30);

/// The game's natives this module calls; the tests give a fake.
pub(super) trait Siren {
    /// Whether the copy's alarm sounds (`IS_VEHICLE_ALARM_ACTIVATED`).
    fn sounding(&mut self, car: u128) -> bool;
    /// Start the copy's alarm.
    fn start(&mut self, car: u128);
    /// Stop the copy's alarm.
    fn stop(&mut self, car: u128);
    /// The pulse's on part (`on`) or off part on the car this game simulates: hazards and horn.
    fn pulse(&mut self, car: u128, on: bool);
}

/// One shared vehicle's copy as this step sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Car {
    pub(super) id: EntityId,
    /// The game entity of the copy.
    pub(super) guid: u128,
    /// The views say its alarm sounds.
    pub(super) on: bool,
    /// This game simulates it.
    pub(super) simulating: bool,
    /// The server has it as a wreck.
    pub(super) wrecked: bool,
}

/// What this game said of one copy and the views have not followed yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Claim {
    on: bool,
    at: Instant,
    tries: u8,
}

/// What this game knows of one copy's alarm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Kept {
    /// The copy it is about; another starts over.
    guid: u128,
    /// The views' alarm at the last look; none before the first.
    view: Option<bool>,
    /// Whether the copy sounded at the last look.
    sounded: bool,
    /// When this game last started or stopped it.
    wrote: Option<Instant>,
    /// When this game started it, while it has not sounded since.
    started: Option<Instant>,
    claim: Option<Claim>,
    /// Since when it pulses, and whether this game lit the simulated car's pulse.
    pulse: Option<Instant>,
    lit: bool,
}

impl Kept {
    /// Whether this game made the copy sound, and should quiet it when it lets it go.
    fn sounded_here(&self) -> bool {
        self.wrote.is_some() && self.sounded || self.lit
    }
}

/// What this game knows of every copy's alarm.
#[derive(Debug, Default)]
pub(super) struct Alarms {
    kept: BTreeMap<EntityId, Kept>,
    looked: Option<Instant>,
}

/// Whether a pulse that began at `since` is in its on part at `now`.
pub(super) fn pulsing(since: Instant, now: Instant) -> bool {
    let into = now.saturating_duration_since(since).as_millis() % PULSE_PERIOD.as_millis();
    into < PULSE_ON.as_millis()
}

/// The status flags a copy shows: with [`Means::HornAndHazards`] and the alarm on, the driver's
/// hazards are the pulse's and the horn sounds in its on part; otherwise `flags` as they are.
pub(super) fn shown_flags(means: Means, flags: u16, alarm: bool, pulse_on: bool) -> u16 {
    if means != Means::HornAndHazards || !alarm {
        return flags;
    }
    let without = flags & !(status::HAZARD | status::HORN);
    if pulse_on {
        without | status::HAZARD | status::HORN
    } else {
        without
    }
}

/// Since when a copy pulses its alarm (kept in `since`), and whether the pulse is on at `now`;
/// false with [`Means::GameAlarm`] or the alarm off.
pub(super) fn pulse_now(
    means: Means,
    alarm: bool,
    since: &mut Option<Instant>,
    now: Instant,
) -> bool {
    if means != Means::HornAndHazards || !alarm {
        *since = None;
        return false;
    }
    pulsing(*since.get_or_insert(now), now)
}

/// The alarm packet of `car`.
fn said(car: &Car, on: bool) -> ToServer {
    ToServer::Alarm {
        entity: car.id.get(),
        on,
    }
}

impl Alarms {
    /// This frame's look at `cars`, by `means`: what to tell the server. The copies gone from
    /// `cars` are forgotten; those this game made sound are returned in `quiet` to stop.
    pub(super) fn step(
        &mut self,
        means: Means,
        siren: &mut impl Siren,
        cars: &[Car],
        now: Instant,
    ) -> (Vec<ToServer>, Vec<u128>) {
        let quiet = self.forget(cars);
        let told = match means {
            Means::GameAlarm => {
                let due = self
                    .looked
                    .is_none_or(|at| now.saturating_duration_since(at) >= ALARM_EVERY);
                if !due {
                    return (Vec::new(), quiet);
                }
                self.looked = Some(now);
                cars.iter()
                    .filter_map(|car| self.look(siren, car, now))
                    .collect()
            }
            Means::HornAndHazards => cars
                .iter()
                .filter_map(|car| self.pulse(siren, car, now))
                .collect(),
        };
        (told, quiet)
    }

    /// Forget the copies not among `cars`: the guids of those this game made sound.
    fn forget(&mut self, cars: &[Car]) -> Vec<u128> {
        let mut quiet = Vec::new();
        self.kept.retain(|id, kept| {
            let there = cars
                .iter()
                .any(|car| car.id == *id && car.guid == kept.guid);
            if !there && kept.sounded_here() {
                quiet.push(kept.guid);
            }
            there
        });
        quiet
    }

    /// What this game knows of `car`'s copy, starting over for a new copy.
    fn entry(&mut self, car: &Car) -> &mut Kept {
        let kept = self.kept.entry(car.id).or_default();
        if kept.guid != car.guid {
            *kept = Kept {
                guid: car.guid,
                ..Kept::default()
            };
        }
        kept
    }

    /// [`Means::GameAlarm`]: start or stop the copy as the views say, and what to say of it.
    fn look(&mut self, siren: &mut impl Siren, car: &Car, now: Instant) -> Option<ToServer> {
        let kept = self.entry(car);
        let on = car.on && !car.wrecked;
        let sounding = siren.sounding(car.guid);
        let (first, was) = (kept.view.is_none(), kept.sounded);
        let view_rose = on && kept.view != Some(true);
        let view_fell = !on && kept.view == Some(true);
        let settling = kept
            .wrote
            .is_some_and(|at| now.saturating_duration_since(at) < SETTLE);
        kept.view = Some(on);
        kept.sounded = sounding;
        if sounding {
            kept.started = None;
        }
        if view_rose && !sounding {
            siren.start(car.guid);
            (kept.wrote, kept.started) = (Some(now), Some(now));
            tracing::info!("vehicle copy {}: alarm started (the game's alarm)", car.id);
            return None;
        }
        if view_fell && sounding {
            siren.stop(car.guid);
            kept.wrote = Some(now);
            tracing::info!("vehicle copy {}: alarm stopped", car.id);
            return None;
        }
        if car.wrecked {
            return None;
        }
        let rose = sounding && (!was || first);
        if rose && !on && !settling {
            tracing::info!("vehicle copy {}: alarm sounds by itself, said", car.id);
            return claim(kept, car, true, now);
        }
        if car.simulating && on && !sounding {
            let never = kept
                .started
                .is_some_and(|at| now.saturating_duration_since(at) >= START_GRACE);
            if never {
                tracing::info!(
                    "vehicle copy {}: alarm was started but does not sound",
                    car.id
                );
                kept.started = None;
            }
            if never || was {
                return claim(kept, car, false, now);
            }
        }
        again(kept, car, (on, sounding), now)
    }

    /// [`Means::HornAndHazards`]: pulse the car this game simulates, and say its end.
    fn pulse(&mut self, siren: &mut impl Siren, car: &Car, now: Instant) -> Option<ToServer> {
        let kept = self.entry(car);
        if !car.on || car.wrecked {
            if kept.pulse.take().is_some() {
                tracing::info!("vehicle copy {}: alarm stopped", car.id);
            }
            kept.claim = None;
            if kept.lit {
                siren.pulse(car.guid, false);
                kept.lit = false;
            }
            return None;
        }
        let fresh = kept.pulse.is_none();
        let since = *kept.pulse.get_or_insert(now);
        if fresh {
            tracing::info!("vehicle copy {}: alarm started (horn and hazards)", car.id);
        }
        if !car.simulating {
            return None;
        }
        let lit = pulsing(since, now);
        if lit != kept.lit {
            siren.pulse(car.guid, lit);
            kept.lit = lit;
        }
        if now.saturating_duration_since(since) < PULSE_LASTS {
            return None;
        }
        match kept.claim {
            None => claim(kept, car, false, now),
            Some(_) => again(kept, car, (true, false), now),
        }
    }
}

/// Say `on` of `car` now, as a new claim.
fn claim(kept: &mut Kept, car: &Car, on: bool, now: Instant) -> Option<ToServer> {
    kept.claim = Some(Claim {
        on,
        at: now,
        tries: 1,
    });
    Some(said(car, on))
}

/// Say the open claim again after [`REPORT_AGAIN`], at most [`CLAIM_TRIES`] times, while what it
/// said still holds (`on`: the views' alarm, `sounding`: the copy's) and the views do not have it.
fn again(
    kept: &mut Kept,
    car: &Car,
    (on, sounding): (bool, bool),
    now: Instant,
) -> Option<ToServer> {
    let claim = kept.claim?;
    let holds = if claim.on {
        sounding && !on
    } else {
        car.simulating && on && !sounding
    };
    if !holds {
        kept.claim = None;
        return None;
    }
    let due = now.saturating_duration_since(claim.at) >= REPORT_AGAIN;
    if !due || claim.tries >= CLAIM_TRIES {
        return None;
    }
    kept.claim = Some(Claim {
        at: now,
        tries: claim.tries + 1,
        ..claim
    });
    Some(said(car, claim.on))
}
