// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One game's sync, as the world takes it: its player's motion checked and kept, its reports of
//! the entities it simulates, the entities' upkeep, and what its view is made of. The server
//! reads the sync with the player's viewer and makes the view under the viewer's own lock
//! (`crate::app::sync`).
use std::time::Instant;

use romevi_session::entity::{EntityId, Kind};
use romevi_session::state::Sync;
use romevi_session::{Error, Motion, PlayerId, Transform, action};

use crate::world::checks::Check;
use crate::world::decisions::Decisions;
use crate::world::entities::bounds::{REPAIR, REPORT_CHECK, Receipt, Reported};
use crate::world::entities::{self, Happening, Lifetimes, ReportRules};
use crate::world::fights::bounds::HEALTH_CHECK;
use crate::world::fights::{Death, HealthRules, within_health};
use crate::world::rules::told;
use crate::world::views::{self, Candidate};
use crate::world::{Moment, World, motion};

/// What a sync leaves once the world took it.
pub(crate) struct Synced {
    /// What happened to the entities, told.
    pub(crate) decisions: Decisions,
    /// The player died, as their game reported.
    pub(crate) death: Option<Death>,
    /// What the player's view is made of.
    pub(crate) view: ViewParts,
}

/// The owner's rules of what a game's sync may say.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SyncRules {
    /// Of the entities it simulates.
    pub(crate) entities: ReportRules,
    /// Of a player on foot who turns up far away after a silence.
    pub(crate) silence: Check,
    /// Of the player's health.
    pub(crate) health: HealthRules,
}

/// What a player's view is made of, taken under the world's lock and made after it.
pub(crate) struct ViewParts {
    /// Where the viewer is; none sees nothing.
    pub(crate) at: Option<Transform>,
    /// The other players of the viewer's bucket, as the viewer is shown them.
    pub(crate) others: Vec<(PlayerId, Option<Transform>)>,
    /// Those of them shown an older pose, as they stand still.
    pub(crate) held: Vec<PlayerId>,
    pub(crate) header: views::Header,
    /// The entities that may be in the view.
    pub(crate) candidates: Vec<Candidate>,
}

impl<L> World<L> {
    /// Take `sync` from player `id`'s game: only after the game reported the current world in
    /// free roam (and, on a server that spawns, after its spawn) is its state taken and others
    /// shown to it; a sample the motion checks refuse is not stored, and what the owner's `rules`
    /// find is said. `lifetimes` (the owner's
    /// settings) is read only when the entities' upkeep is due. The seat must be there.
    pub(crate) fn take_sync(
        &mut self,
        id: PlayerId,
        sync: &Sync,
        moment: Moment,
        rules: SyncRules,
        lifetimes: impl FnOnce() -> Lifetimes,
    ) -> Result<Synced, Error> {
        let epoch = self.world_epoch;
        let seat = self.seats.get_mut(&id).ok_or(Error::Key)?;
        seat.heard = Some(moment.now);
        let in_world = seat.loaded == Some(epoch) && (!moment.requires_spawn || seat.spawned);
        let current = sync.epoch == epoch;
        let seeing = in_world && current;
        let mut decisions = Decisions::default();
        let far =
            seeing && self.silent_travel(id, sync, (rules.silence, moment.now), &mut decisions);
        let health = HealthRules {
            check: self.health_check(id, sync, (rules.health, moment.now), &mut decisions),
            ..rules.health
        };
        let (mut happenings, death) =
            self.take_motion(id, sync, (seeing && !far, moment), health)?;
        if seeing {
            let reports = (sync, rules.entities);
            happenings.extend(self.take_reports(id, reports, moment, &mut decisions));
        }
        happenings.extend(self.maintain_entities(moment.now, moment.requires_spawn, lifetimes));
        self.keep_feed(id);
        told(happenings, &mut decisions);
        if !self.carries.is_empty() {
            decisions.extend(self.check_carries(moment.requires_spawn));
        }
        let entities = &self.entities;
        if let Some(gone) = self
            .vehicle_looks
            .forget_gone(|vehicle| entities.get(vehicle).is_some())
        {
            decisions.everyone.push(gone);
        }
        self.follow_sits(id, &mut decisions);
        Ok(Synced {
            decisions,
            death,
            view: self.view_parts(id, seeing, moment),
        })
    }

    /// The owner's rule of the health in `sync`, which is said in `decisions` when it is above
    /// its limits.
    fn health_check(
        &mut self,
        id: PlayerId,
        sync: &Sync,
        (rules, now): (HealthRules, Instant),
        decisions: &mut Decisions,
    ) -> Check {
        let combat = sync
            .sample
            .and_then(|sample| sample.unpack().ok())
            .filter(|pose| within_health(*pose, rules.most).is_some())
            .and_then(|pose| pose.combat());
        if let Some(combat) = combat {
            let detail = || format!("health {} of {}", combat.health, combat.max_health);
            self.found(decisions, id, (HEALTH_CHECK, rules.check), detail, now);
        }
        rules.check
    }

    /// The player's motion from `sync`, kept when it is newer, `taken` (in the world and of the
    /// current one) and the checks accept it; the seat they left, and a death their game
    /// reported.
    fn take_motion(
        &mut self,
        id: PlayerId,
        sync: &Sync,
        (taken, moment): (bool, Moment),
        health: HealthRules,
    ) -> Result<(Vec<Happening>, Option<Death>), Error> {
        let transform = sync
            .sample
            .map(|sample| sample.unpack())
            .transpose()?
            .map(motion::sanitize)
            .map(|pose| match health.check {
                Check::Refuse => within_health(pose, health.most).unwrap_or(pose),
                Check::Off | Check::Log => pose,
            });
        let motion = Motion {
            sequence: sync.sequence,
            transform,
        };
        let World {
            players,
            seats,
            entities,
            ..
        } = self;
        let seat = seats.get_mut(&id).ok_or(Error::Key)?;
        let player = players.get_mut(&id).ok_or(Error::BadFrame)?;
        let newer = player.motion.is_none_or(|old| motion.is_newer_than(old));
        // The checker remembers what it accepts: it is asked only when all else holds.
        let accepted = newer && taken && seat.motion.accept(transform, moment.now);
        let mut happenings = Vec::new();
        let mut death = None;
        if accepted {
            player.motion = Some(motion);
            seat.idle.update(transform, moment.now);
            if let Some(pose) = transform {
                seat.model = pose.model();
                let when = (moment.now, moment.clock);
                death = seat.standing.observe_healing(pose, when, health.regen);
            }
            let in_vehicle = transform
                .is_some_and(|pose| pose.ride().is_some() || pose.action().has(action::IN_VEHICLE));
            if let Some((entity, seat)) = entities.observe(id, in_vehicle, moment.now) {
                happenings.push(Happening::Left {
                    player: id,
                    entity,
                    seat,
                });
            }
        }
        if accepted {
            self.pose_changed();
        }
        Ok((happenings, death))
    }

    /// Whether `sync` has the player on foot farther away than they get after a silence, and the
    /// owner's rule refuses it ([`motion::MotionCheck::beyond_silence`]). One carried is where
    /// their carrier is.
    fn silent_travel(
        &mut self,
        id: PlayerId,
        sync: &Sync,
        (check, now): (Check, Instant),
        decisions: &mut Decisions,
    ) -> bool {
        let pose = sync.sample.and_then(|sample| sample.unpack().ok());
        let Some(metres) = self
            .seats
            .get(&id)
            .zip(pose)
            .and_then(|(seat, pose)| seat.motion.beyond_silence(pose, now))
        else {
            return false;
        };
        let detail = || format!("on foot {metres:.0} m away after a silence");
        self.carry_of(id).is_none()
            && self.found(decisions, id, (motion::SILENT_TRAVEL, check), detail, now)
    }

    /// The game's reports of the entities it simulates, under the owner's rules: what died or was
    /// destroyed by them, and what goes to another game.
    fn take_reports(
        &mut self,
        id: PlayerId,
        (sync, rules): (&Sync, ReportRules),
        moment: Moment,
        decisions: &mut Decisions,
    ) -> Vec<Happening> {
        let mut happenings = Vec::new();
        let receipt = Receipt {
            now: moment.now,
            player: self.pose(id).map(|pose| pose.position()),
            rules,
        };
        for report in &sync.reports {
            let was = self.entities.destroyed(report.id);
            let from = (id, sync.sequence);
            let reported = self.entities.report_within(from, report, &receipt);
            self.say_report(id, (report.id, &reported), &receipt, decisions);
            if reported.hand_over {
                let ambient = self.entities.get(report.id).is_some_and(|e| e.ambient());
                let handed = self.entities.lost(id, report.id, moment.now);
                // The streets' own go from game to game all the time: the resources are not told.
                happenings.extend(handed.unwrap_or_default().into_iter().filter(|_| !ambient));
            }
            if !reported.taken {
                continue;
            }
            self.entities.remember(report.id, moment.clock);
            if was || !self.entities.destroyed(report.id) {
                continue;
            }
            let Some(entity) = self.entities.get(report.id) else {
                continue;
            };
            happenings.push(if entity.kind == Kind::Ped {
                let (killer, weapon) = crate::world::peds::credited(&entity.life, moment.now);
                entities::Happening::Died {
                    entity: report.id,
                    killer,
                    weapon,
                }
            } else {
                entities::Happening::Destroyed { entity: report.id }
            });
        }
        happenings
    }

    /// What the owner's rules found in a report of `entity` from `id`'s game, said in `decisions`.
    fn say_report(
        &mut self,
        id: PlayerId,
        (entity, reported): (EntityId, &Reported),
        receipt: &Receipt,
        decisions: &mut Decisions,
    ) {
        let rules = receipt.rules;
        for (rule, check, outside) in [
            (REPORT_CHECK, rules.place, reported.place),
            (REPAIR, rules.repair, reported.repair),
        ] {
            if let Some(outside) = outside {
                let detail = || format!("entity {} {outside}", entity.get());
                self.found(decisions, id, (rule, check), detail, receipt.now);
            }
        }
    }

    /// What player `id`'s view is made of; a player not `seeing` the world sees nothing of it.
    /// A player standing still is shown as they were shown before, for a while
    /// ([`crate::world::motion::IdlePose`]). A spectator's view is made from their feed, and
    /// nobody is shown a spectator's parked body.
    fn view_parts(&self, id: PlayerId, seeing: bool, moment: Moment) -> ViewParts {
        let at = if seeing { self.viewpoint(id) } else { None };
        let bucket = self.entities.routing.bucket_of(id);
        let mut held = Vec::new();
        let others: Vec<(PlayerId, Option<Transform>)> = self
            .players
            .values()
            .filter(|other| other.id != id && self.entities.routing.bucket_of(other.id) == bucket)
            .filter(|other| !self.spectating(other.id))
            .map(|other| {
                let pose = other.motion.and_then(|motion| motion.transform);
                let shown = pose.map(|pose| match self.seats.get(&other.id) {
                    Some(seat) => {
                        let shown = seat.idle.show(pose, moment.now);
                        if shown != pose {
                            held.push(other.id);
                        }
                        seat.standing.apply(shown)
                    }
                    None => pose,
                });
                (other.id, shown)
            })
            .collect();
        ViewParts {
            at,
            others,
            held,
            header: views::Header {
                time: moment.clock,
                revision: self.revision,
                epoch: self.world_epoch,
            },
            candidates: views::candidates(id, at, &self.entities),
        }
    }
}
