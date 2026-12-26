// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Car alarms, this game's side (protocol 42): the server keeps whether a vehicle's alarm sounds
//! (`romevi_session::entity::VehicleDetail::alarm`), every game sounds its copy while it does,
//! and a game says when an alarm went off on its copy, or, simulating the car, ran out
//! (`vehicle.alarm`). The decisions alone, over [`Siren`] (the game's natives, `alarm_game`; the
//! tests give a fake).
//!
//! It is the game's own alarm. A copy whose view turned on (or that is first seen on) and is silent is
//! started; one whose view turned off is stopped when it sounds or this game started it. The game
//! draws a length of one to two minutes for each start, so a copy that falls silent before the
//! simulating game's is started again. A copy that begins to sound while its view is off, and not
//! within [`SETTLE`] of this game's own start or stop, is said (`on`), again after [`REPORT_AGAIN`]
//! while the views have not followed, at most [`CLAIM_TRIES`] times. The game that simulates the car
//! says `off` when its copy falls silent with the view on, or never sounded within [`START_GRACE`]
//! of this game's start (a model without an alarm). A copy that sounds on after a stop is not said
//! again. A copy made again starts over.
//!
//! What the alarm's natives do was read in the game's code (`docs/design/NATIVES-TRACED.md`,
//! "A car's alarm").

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::EntityId;
use romevi_session::packet::ToServer;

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
/// The game's natives this module calls; the tests give a fake.
pub(super) trait Siren {
    /// Whether the copy's alarm sounds (`IS_VEHICLE_ALARM_ACTIVATED`).
    fn sounding(&mut self, car: u128) -> bool;
    /// Start the copy's alarm.
    fn start(&mut self, car: u128);
    /// Stop the copy's alarm, so that nothing sets it off again by itself either.
    fn stop(&mut self, car: u128);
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
    /// This game started it and has not stopped it: the start also arms the car.
    armed: bool,
    claim: Option<Claim>,
}

/// What this game knows of every copy's alarm.
#[derive(Debug, Default)]
pub(super) struct Alarms {
    kept: BTreeMap<EntityId, Kept>,
    looked: Option<Instant>,
}

/// The alarm packet of `car`.
fn said(car: &Car, on: bool) -> ToServer {
    ToServer::Alarm {
        entity: car.id.get(),
        on,
    }
}

impl Alarms {
    /// This frame's look at `cars`: what to tell the server. The copies gone from `cars` are
    /// forgotten; those this game started are returned to stop.
    pub(super) fn step(
        &mut self,
        siren: &mut impl Siren,
        cars: &[Car],
        now: Instant,
    ) -> (Vec<ToServer>, Vec<u128>) {
        let quiet = self.forget(cars);
        let due = self
            .looked
            .is_none_or(|at| now.saturating_duration_since(at) >= ALARM_EVERY);
        if !due {
            return (Vec::new(), quiet);
        }
        self.looked = Some(now);
        let told = cars.iter().filter_map(|car| self.look(siren, car, now));
        (told.collect(), quiet)
    }

    /// Forget the copies not among `cars`: the guids of those this game started.
    fn forget(&mut self, cars: &[Car]) -> Vec<u128> {
        let mut quiet = Vec::new();
        self.kept.retain(|id, kept| {
            let there = cars
                .iter()
                .any(|car| car.id == *id && car.guid == kept.guid);
            if !there && kept.armed {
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

    /// Start or stop the copy as the views say, and what to say of it.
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
        // Its own length ran out before the simulating game's.
        let too_short = on && was && !sounding && !car.simulating;
        if view_rose && !sounding || too_short {
            siren.start(car.guid);
            (kept.wrote, kept.started, kept.armed) = (Some(now), Some(now), true);
            tracing::info!("vehicle copy {}: alarm started", car.id);
            return None;
        }
        if view_fell && (sounding || kept.armed) {
            siren.stop(car.guid);
            (kept.wrote, kept.started, kept.armed) = (Some(now), None, false);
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
