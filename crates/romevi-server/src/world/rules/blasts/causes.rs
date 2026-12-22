// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A reported blast against the owner's rules of what a game may report
//! (`crate::world::blasts::causes`): its cause, and how many a minute.
use romevi_session::PlayerId;
use romevi_session::blast::Refusal;

use super::Timing;
use crate::world::World;
use crate::world::blasts::causes::{CHECK, Cause, Reported};
use crate::world::blasts::distance;
use crate::world::checks::Check;
use crate::world::decisions::Decisions;
use crate::world::roster::Sight;

/// An explosion or a fire a game reported, which every other check took.
pub(super) struct Sighted {
    /// `explosion` or `fire`, for the log.
    pub(super) what: &'static str,
    pub(super) at: [f32; 3],
    /// It ends a launch of the claimer's.
    pub(super) detonation: bool,
    /// The shared vehicle it names, which the claimer's game simulates.
    pub(super) vehicle: Option<u64>,
    /// The player it sets alight.
    pub(super) target: Option<PlayerId>,
}

impl<L: Sight> World<L> {
    /// Whether the owner's rules take `blast` from `claimer`'s game: one past the minute's
    /// number, or with no cause the server knows of, is said in `decisions` and, when they
    /// refuse, not taken.
    pub(super) fn blast_grounds(
        &mut self,
        decisions: &mut Decisions,
        claimer: PlayerId,
        blast: &Sighted,
        timing: Timing,
    ) -> Result<(), Refusal> {
        let (rules, now) = (timing.claims, timing.moment.now);
        let within = self.blasts.within_minute(claimer, rules.per_minute, now);
        if !within {
            let detail = || {
                let most = rules.per_minute;
                format!("more than {most} explosions and fires in a minute")
            };
            if self.found(decisions, claimer, (CHECK, rules.check), detail, now) {
                return Err(Refusal::Budget);
            }
        }
        let place = self
            .blast_place(claimer, timing.moment.requires_spawn)
            .ok_or(Refusal::Claimer)?;
        let cause = self.blast_cause(claimer, place, blast, timing);
        let bucket = self.blast_bucket(Some(claimer));
        match cause {
            // What a blast set off sets off nothing more, or a chain would reach anywhere.
            Some(Cause::Aftermath) => Ok(()),
            Some(_) => {
                self.blasts.trace(blast.at, bucket, now);
                Ok(())
            }
            None => {
                let away = distance(place, blast.at);
                let detail = || format!("{} {away:.0} m from them, of no known cause", blast.what);
                if self.found(decisions, claimer, (CHECK, rules.check), detail, now) {
                    Err(Refusal::Cause)
                } else {
                    Ok(())
                }
            }
        }
    }

    /// What set off `blast`; anything counts as near when the rule is off.
    fn blast_cause(
        &self,
        claimer: PlayerId,
        place: [f32; 3],
        blast: &Sighted,
        timing: Timing,
    ) -> Option<Cause> {
        let rules = timing.claims;
        let near = distance(place, blast.at) <= rules.reach;
        match blast.target {
            _ if rules.check == Check::Off => return Some(Cause::Near),
            // Their own burning is always theirs to report.
            Some(target) if target == claimer => return Some(Cause::Near),
            // A fire on another player is lit from near them.
            Some(_) => return near.then_some(Cause::Near),
            None => {}
        }
        let vehicle = blast
            .vehicle
            .and_then(romevi_session::entity::EntityId::new)
            .and_then(|id| self.entities.get(id))
            .map(|vehicle| vehicle.position());
        let seat = self.seats.get(&claimer)?;
        let reported = Reported {
            at: blast.at,
            bucket: self.blast_bucket(Some(claimer)),
            place,
            detonation: blast.detonation,
            vehicle,
            rays: &seat.standing.rays,
        };
        self.blasts.cause(&reported, rules.reach, timing.moment.now)
    }
}
