// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One game's sync, as the world takes it: its player's motion checked and kept, its reports of
//! the entities it simulates, the entities' upkeep, and what its view is made of. The server
//! reads the sync with the player's viewer and makes the view under the viewer's own lock
//! (`crate::app::sync`).
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use romevi_session::entity::{EntityId, Kind, player_flag};
use romevi_session::state::Sync;
use romevi_session::{Error, Motion, PlayerId, Transform, action};

use crate::world::checks::Check;
use crate::world::decisions::Decisions;
use crate::world::entities::bounds::{REPAIR, REPORT_CHECK, Receipt, Reported};
use crate::world::entities::{self, Happening, Lifetimes, ReportRules};
use crate::world::fights::bounds::HEALTH_CHECK;
use crate::world::fights::{Death, HealthRules, within_health};
use crate::world::respawns::Place;
use crate::world::rules::told;
use crate::world::rules::vehicles::repair_service::StationRepair;
use crate::world::sight::pairs::Lens;
use crate::world::sight::points::Eye;
use crate::world::sight::{self, Marks, Scene, Subject};
use crate::world::spectators::Feed;
use crate::world::views::{self, Candidate, LEAVE_RADIUS, Seen, Viewer};
use crate::world::{Moment, World, motion};

/// What the world made of a sync it took.
pub(crate) struct Applied {
    /// What happened to the entities, told.
    pub(crate) decisions: Decisions,
    /// The player died, as their game reported.
    pub(crate) death: Option<Death>,
    /// Whether the player sees the world: what [`World::view_parts`] asks.
    pub(crate) seeing: bool,
}

/// A sync taken and its view's parts read at once: for the tests of the rules.
#[cfg(test)]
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
    /// The switches of the game's own Repair at its gas stations: a health rise there is not
    /// said as a game's own repair.
    pub(crate) stations: StationRepair,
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
    /// Whose sight the view is judged with: the viewer's, or for a spectator who follows a
    /// player that player's (their eye and the marks that apply to them), so the spectator is
    /// sent what the player is sent. Their eye as sight takes it (none sees nothing).
    pub(crate) me: PlayerId,
    pub(crate) eye: Option<Eye>,
    /// What a spectator follows: always shown to them.
    pub(crate) followed: Option<Subject>,
    /// Which shared entity each of the other players sits in.
    pub(crate) rides: Vec<(PlayerId, EntityId)>,
    /// Each fastened entity and what it hangs from in the end (a player's id or an entity's):
    /// shown exactly with it.
    pub(crate) hung: Arc<[(EntityId, u64)]>,
    /// What blocks sight, and the resources' marks, as they were under the lock.
    pub(crate) scene: Arc<Scene>,
    pub(crate) marks: Arc<Marks>,
    /// Who of them fired lately, heard how far.
    pub(crate) shots: BTreeMap<Subject, f32>,
    /// Whom of them the viewer cannot hurt, for their hit marker.
    pub(crate) spared: Vec<u64>,
    pub(crate) now: Instant,
}

impl ViewParts {
    /// Whether `viewer`'s sync, which came at `came`, is answered with a view
    /// ([`crate::world::views::brisk`]).
    pub(crate) fn due(&self, viewer: &mut Viewer, came: Instant) -> bool {
        let listed = viewer.listing();
        let brisk = views::brisk::brisk(self.at, &self.others, &self.candidates, listed);
        viewer.answers.due(brisk, came)
    }

    /// The view these parts make for `viewer`, a delta against what its game confirmed
    /// (`ack`): first what the viewer cannot see is left out (`settings`, the owner's), then
    /// the view is made of the rest, and what it dropped is noted.
    pub(crate) fn view(
        &mut self,
        viewer: &mut Viewer,
        settings: &sight::Settings,
        ack: u32,
    ) -> Vec<u8> {
        let listed = viewer.listed();
        let lens = Lens {
            viewer: self.me,
            scene: &self.scene,
            marks: &self.marks,
            settings,
        };
        let subject_of = crate::world::rules::sight::subject_of;
        let hung = self.hung.iter().map(|(id, root)| (*id, subject_of(*root)));
        let hung: Vec<(EntityId, Subject)> = hung.collect();
        let seen = Seen {
            others: &mut self.others,
            candidates: &mut self.candidates,
            rides: &self.rides,
            hung: &hung,
            followed: self.followed,
            shots: &self.shots,
        };
        viewer.see(self.eye, seen, (lens, self.now));
        let view = viewer.view_of(self.at, (&self.others, &self.candidates), self.header, ack);
        viewer.note_dropped(listed, self.now);
        view
    }
}

#[cfg(test)]
impl<L> World<L> {
    /// [`World::apply_sync`] for a sync that came just now, and its view's parts.
    pub(crate) fn take_sync(
        &mut self,
        id: PlayerId,
        sync: &Sync,
        moment: Moment,
        rules: SyncRules,
        lifetimes: impl FnOnce() -> Lifetimes,
    ) -> Result<Synced, Error> {
        let applied = self.apply_sync(id, (sync, moment.now), moment, rules, lifetimes)?;
        Ok(Synced {
            decisions: applied.decisions,
            death: applied.death,
            view: self.view_parts(id, applied.seeing, moment),
        })
    }
}

impl<L> World<L> {
    /// Take `sync`, which came at `came`, from player `id`'s game: only after the game reported the current world in
    /// free roam (and, on a server that spawns, after its spawn) is its state taken and others
    /// shown to it; a sample the motion checks refuse is not stored, and what the owner's `rules`
    /// find is said. `lifetimes` (the owner's
    /// settings) is read only when the entities' upkeep is due. The seat must be there.
    pub(crate) fn apply_sync(
        &mut self,
        id: PlayerId,
        (sync, came): (&Sync, Instant),
        moment: Moment,
        rules: SyncRules,
        lifetimes: impl FnOnce() -> Lifetimes,
    ) -> Result<Applied, Error> {
        let epoch = self.world_epoch;
        let seat = self.seats.get_mut(&id).ok_or(Error::Key)?;
        seat.heard = Some(moment.now);
        self.entities.synced(id, sync.sequence, moment.now);
        let in_world = seat.loaded == Some(epoch) && (!moment.requires_spawn || seat.spawned);
        let current = sync.epoch == epoch;
        let seeing = in_world && current;
        let mut decisions = Decisions::default();
        let far = seeing && self.silent_travel(id, sync, (rules.silence, came), &mut decisions);
        let health = HealthRules {
            check: self.health_check(id, sync, (rules.health, moment.now), &mut decisions),
            ..rules.health
        };
        let (mut happenings, death) =
            self.take_motion(id, (sync, came), (seeing && !far, moment), health)?;
        if seeing {
            let reports = (sync, (rules.entities, rules.stations));
            happenings.extend(self.take_reports(id, reports, moment, &mut decisions));
        }
        let mut read = None;
        happenings.extend(
            self.maintain_entities(moment.now, moment.requires_spawn, || {
                let lifetimes = lifetimes();
                read = Some(lifetimes);
                lifetimes
            }),
        );
        self.keep_feed(id);
        decisions.extend(self.settle_fastening(id, moment.now));
        decisions.extend(self.settle_fastened_entities(moment.now));
        decisions.extend(self.settle_aim(id));
        decisions.extend(self.settle_held(id, moment));
        told(happenings, &mut decisions);
        if let Some(lifetimes) = read {
            decisions.extend(self.maintain_map_objects(lifetimes.map_objects, moment));
            decisions.extend(self.end_stale_alarms(moment.now));
        }
        if !self.carries.is_empty() {
            decisions.extend(self.check_carries(moment.requires_spawn));
        }
        self.follow_sit(id, &mut decisions);
        self.forget_gone(&mut decisions);
        Ok(Applied {
            decisions,
            death,
            seeing,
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
        (sync, came): (&Sync, Instant),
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
        let carried = self.carried(id, moment.now);
        let faster = self.faster(id);
        let World {
            players,
            seats,
            entities,
            ..
        } = self;
        let seat = seats.get_mut(&id).ok_or(Error::Key)?;
        let player = players.get_mut(&id).ok_or(Error::BadFrame)?;
        let newer = player.motion.is_none_or(|old| motion.is_newer_than(old));
        // A fastened player goes where their target takes them: their speed is not judged.
        if carried && newer && taken {
            seat.motion.restart();
        }
        // The checker remembers what it accepts: it is asked only when all else holds.
        let accepted = newer && taken && seat.motion.accept_at(transform, came, faster);
        let mut happenings = Vec::new();
        let mut death = None;
        if accepted {
            player.motion = Some(motion);
            seat.idle.update(transform, moment.now);
            death = transform.and_then(|pose| stood(seat, pose, moment, health));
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
        // Filed again with each of the player's own syncs, whatever moved them.
        self.file_player(id);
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

    /// A ped is out of its seat in the game that simulates it: what the resources are told (nothing
    /// of the streets' own, of which there are many).
    fn fallen(&mut self, ped: EntityId, now: Instant) -> Option<Happening> {
        let (entity, seat) = self.entities.unseat_ped(ped, now)?;
        let ambient = self.entities.get(ped).is_some_and(|ped| ped.ambient());
        (!ambient).then_some(Happening::Left {
            player: entities::holder(ped),
            entity,
            seat,
        })
    }

    /// The game's reports of the entities it simulates, under the owner's rules: what died or was
    /// destroyed by them, and what goes to another game.
    fn take_reports(
        &mut self,
        id: PlayerId,
        (sync, (rules, stations)): (&Sync, (ReportRules, StationRepair)),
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
            let reported = self.quiet_station_repair(id, (report.id, reported), stations);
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
            if reported.unseated {
                happenings.extend(self.fallen(report.id, moment.now));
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

    /// `reported` of vehicle `entity` from `id`'s game without its health rise when that may be
    /// a repair bought at a gas station, which its own word mends for everyone.
    fn quiet_station_repair(
        &self,
        id: PlayerId,
        (entity, reported): (EntityId, Reported),
        stations: StationRepair,
    ) -> Reported {
        if reported.repair.is_some() && self.repair_at_station_likely(id, entity, stations) {
            return Reported {
                repair: None,
                ..reported
            };
        }
        reported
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

    /// File player `id` in the grid where their pose is now (nowhere without one).
    pub(crate) fn file_player(&mut self, id: PlayerId) {
        let at = self.pose(id).map(Transform::position);
        self.player_grid.file(id, at);
    }

    /// What player `id`'s view is made of; a player not `seeing` the world sees nothing of it.
    /// A player standing still is shown as they were shown before, for a while
    /// ([`crate::world::motion::IdlePose`]). A spectator's view is made from their feed, and
    /// nobody is shown a spectator's parked body. The other players are those of the viewer's
    /// bucket the grid finds near the view, in id order.
    pub(crate) fn view_parts(&self, id: PlayerId, seeing: bool, moment: Moment) -> ViewParts {
        let at = if seeing { self.viewpoint(id) } else { None };
        let bucket = self.entities.routing.bucket_of(id);
        let (me, eye_of, followed) = self.sight_of(id, at);
        let near = at.map_or_else(Vec::new, |at| {
            self.player_grid.near(at.position(), LEAVE_RADIUS)
        });
        let mut held = Vec::new();
        let others: Vec<(PlayerId, Option<Transform>)> = near
            .iter()
            .filter_map(|other| self.players.get(other))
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
        let rides = others
            .iter()
            .filter_map(|(other, _)| Some((*other, self.entities.seat_of(*other)?.0)))
            .collect();
        let candidates = views::candidates(id, at, &self.entities);
        let shots = self.heard(&others, &candidates, moment.now);
        let spared = self.spared(id, &others, &candidates);
        ViewParts {
            at,
            others,
            held,
            header: views::Header {
                time: moment.clock,
                revision: self.revision,
                epoch: self.world_epoch,
            },
            candidates,
            me,
            eye: eye_of.map(|pose| eye(pose, bucket)),
            followed,
            rides,
            hung: self.fastenings.roots(),
            scene: self.sight.scene(),
            marks: self.sight.marks(),
            shots,
            spared,
            now: moment.now,
        }
    }
}

impl<L> World<L> {
    /// Whose sight player `id`'s view (made from `at`) is judged with, the pose their eye is
    /// at, and what they follow: a spectator who follows a player sees with that player's eye
    /// and marks; one who follows an entity or watches a place sees from there.
    fn sight_of(
        &self,
        id: PlayerId,
        at: Option<Transform>,
    ) -> (PlayerId, Option<Transform>, Option<Subject>) {
        match self.spectators.get(id).map(|spectator| spectator.feed) {
            Some(Feed::Player(target)) => (
                target,
                at.and(self.pose(target)).or(at),
                Some(Subject::Player(target)),
            ),
            Some(Feed::Entity(entity)) => (id, at, Some(Subject::Entity(entity))),
            Some(Feed::Point { .. }) | None => (id, at, None),
        }
    }

    /// Which of a view's players and entities fired lately, heard how far.
    fn heard(
        &self,
        others: &[(PlayerId, Option<Transform>)],
        candidates: &[Candidate],
        now: Instant,
    ) -> BTreeMap<Subject, f32> {
        let shots = &self.sight.shots;
        others
            .iter()
            .map(|(other, _)| Subject::Player(*other))
            .chain(
                candidates
                    .iter()
                    .map(|candidate| Subject::Entity(candidate.id())),
            )
            .filter_map(|subject| Some((subject, shots.range(subject, now)?)))
            .collect()
    }
}

/// A viewer's eye as sight takes it: where they are, how what carries them moves, whether they
/// are in a vehicle, and their bucket.
fn eye(pose: Transform, bucket: u32) -> Eye {
    let body = views::body(pose);
    Eye {
        at: body.at,
        velocity: body.velocity,
        in_vehicle: pose.ride().is_some() || pose.action().has(action::IN_VEHICLE),
        bucket,
    }
}

/// `seat`'s player was accepted in `pose`: its model, where they stood and may come back to, and
/// a death it shows.
fn stood<L>(
    seat: &mut crate::world::roster::Seat<L>,
    pose: Transform,
    moment: Moment,
    health: HealthRules,
) -> Option<Death> {
    seat.model = pose.model();
    seat.trail.walked(pose);
    seat.died_at = Some(Place {
        position: pose.position(),
        heading: pose.heading(),
    });
    let invincible = seat.condition & player_flag::INVINCIBLE != 0;
    let when = (moment.now, moment.clock);
    seat.standing
        .observe_healing(pose, when, (invincible, health.regen))
}
