// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game hooks saw, turned into claims: explosions, launches once measured, fires, and
//! the local player's burning.

use std::collections::BTreeMap;
use std::time::Instant;

use romevi_game::hooks::{self, Event, FireTarget, Verdict};
use romevi_game::image::Image;
use romevi_session::PlayerId;
use romevi_session::blast::{Burning, Explosion, Ignition, Launch};
use romevi_session::entity::EntityId;

use crate::platform::telemetry::{self, Entity, Record};

use super::local::Followed;
use super::local::{ASSUMED_SPEED, LAUNCHES, LOCAL, Local, MEASURE_FRAMES, length};
use super::orders::{Pending, claim};

/// The shortest time a launch's two places are measured over, in seconds.
const SHORTEST_MEASURE: f32 = 1e-3;
/// A launch not measured within this many times [`MEASURE_FRAMES`] is dropped.
const MEASURE_TRIES: u64 = 3;
/// The fastest launch speed a record carries, in m/s.
const MAX_SPEED: f32 = 10_000.0;

/// What the hooks saw, with what the frame knows of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Sighting {
    Explosion {
        kind: u32,
        at: [f32; 3],
        scale: f32,
        /// Blamed on the local player.
        own: bool,
        /// The projectile or source entity, to match the local player's launches.
        projectile: u64,
        source: u64,
        /// A stand-in's (blocked) or the server's order: only remembered.
        foreign: bool,
        /// The shared vehicle this game simulates that went off.
        vehicle: Option<EntityId>,
    },
    Launch {
        entity: u64,
        component: u64,
        weapon: u32,
    },
    Fire {
        at: Option<[f32; 3]>,
        on: Burning,
        /// On the local player's ped.
        me: bool,
        foreign: bool,
        /// On a shared vehicle this game simulates.
        vehicle: Option<EntityId>,
    },
}

/// The sightings of one frame's hook events. `local`: the local player's ped (address);
/// `place`: where an entity is; `vehicles`: the shared vehicles this game simulates, by their
/// address here.
pub(crate) fn sightings(
    events: &[Event],
    local: u64,
    place: impl Fn(u64) -> Option<[f32; 3]>,
    vehicles: &BTreeMap<u64, EntityId>,
) -> Vec<Sighting> {
    let shared = |address: u64| vehicles.get(&address).copied().filter(|_| address != 0);
    let mut out = Vec::new();
    for event in events {
        match *event {
            Event::Explosion {
                explosion,
                verdict,
                ordered,
            } => out.push(Sighting::Explosion {
                kind: explosion.kind,
                at: explosion.position,
                scale: explosion.damage_scale,
                own: local != 0 && explosion.owner == local,
                projectile: explosion.projectile,
                source: explosion.source,
                foreign: ordered || verdict == Verdict::Block,
                vehicle: shared(explosion.source).or_else(|| shared(explosion.owner)),
            }),
            Event::Projectile(projectile) if local != 0 && projectile.owner == local => {
                out.push(Sighting::Launch {
                    entity: projectile.entity,
                    component: projectile.component,
                    weapon: projectile.weapon,
                })
            }
            Event::Fire {
                fire,
                verdict,
                ordered,
            } => {
                let me = local != 0 && fire.entity == local;
                let vehicle = match fire.target {
                    FireTarget::Vehicle => shared(fire.entity),
                    _ => None,
                };
                out.push(Sighting::Fire {
                    at: fire.position.or_else(|| place(fire.entity)),
                    on: match fire.target {
                        FireTarget::World => Burning::World,
                        FireTarget::Ped if me => Burning::Player,
                        FireTarget::Vehicle if vehicle.is_some() => Burning::Vehicle,
                        FireTarget::Ped | FireTarget::Vehicle | FireTarget::Object => {
                            Burning::Other
                        }
                    },
                    me,
                    foreign: ordered || verdict == Verdict::Block,
                    vehicle,
                });
            }
            _ => {}
        }
    }
    out
}

/// What one frame's sightings claim. `me`: this player's server id; `frame`: the hooks' frame.
pub(crate) fn decide(
    local: &mut Local,
    sightings: &[Sighting],
    me: Option<PlayerId>,
    frame: u64,
    now: Instant,
) -> Vec<Pending> {
    local.expire(now);
    let mut out = Vec::new();
    for sighting in sightings {
        let claim = match *sighting {
            Sighting::Launch {
                entity,
                component,
                weapon,
            } => {
                follow_launch(local, entity, component, weapon, frame, now);
                None
            }
            Sighting::Explosion { .. } => explosion_claim(local, sighting, now),
            Sighting::Fire { .. } => fire_claim(local, sighting, me, now),
        };
        out.extend(claim);
    }
    out
}

/// A launch of the local player's followed until it is measured; the oldest goes first.
fn follow_launch(
    local: &mut Local,
    entity: u64,
    component: u64,
    weapon: u32,
    frame: u64,
    now: Instant,
) {
    if local.launches.len() == LAUNCHES {
        local.launches.remove(0);
    }
    local.next_launch = local.next_launch.wrapping_add(1);
    local.launches.push(Followed {
        id: local.next_launch,
        entity,
        component,
        weapon,
        seen_frame: frame,
        first: None,
        reported: false,
        left: now,
    });
}

/// An explosion's claim, unless it is another game's or the chain of one this game has.
fn explosion_claim(local: &mut Local, sighting: &Sighting, now: Instant) -> Option<Pending> {
    let Sighting::Explosion {
        kind,
        at,
        scale,
        own,
        projectile,
        source,
        foreign,
        vehicle,
    } = *sighting
    else {
        return None;
    };
    let launch = [projectile, source]
        .into_iter()
        .filter(|address| *address != 0)
        .find_map(|address| {
            local
                .launches
                .iter()
                .position(|l| l.entity == address || l.component == address)
        })
        .map(|i| local.launches.remove(i));
    let mine = own || launch.is_some();
    // A shared vehicle of this game's going off is never another's chain: only
    // this game can claim it.
    let chained = !mine && vehicle.is_none() && local.consequence(at, true, now);
    local.remember(at, true, now);
    if foreign || chained || !at.iter().all(|c| c.is_finite()) {
        return None;
    }
    Some(Pending::Explosion(Explosion {
        seen: 0,
        kind,
        at,
        scale: if scale.is_finite() {
            scale.clamp(0.0, 1.0)
        } else {
            1.0
        },
        own: mine,
        weapon: launch.map_or(0, |l| l.weapon),
        projectile: launch.filter(|l| l.reported).map(|l| l.id),
        vehicle: vehicle.map(|id| u64::from(id.get())),
    }))
}

/// A fire's claim, unless it is another game's or spreading from one this game has.
fn fire_claim(
    local: &mut Local,
    sighting: &Sighting,
    me: Option<PlayerId>,
    now: Instant,
) -> Option<Pending> {
    let Sighting::Fire {
        at,
        on,
        me: mine,
        foreign,
        vehicle,
    } = *sighting
    else {
        return None;
    };
    let at = at.filter(|at| at.iter().all(|c| c.is_finite()))?;
    let spreading = local.consequence(at, false, now);
    local.remember(at, false, now);
    if foreign || spreading {
        return None;
    }
    Some(Pending::Fire(Ignition {
        at,
        on,
        player: if mine { me.map(PlayerId::get) } else { None },
        vehicle: vehicle.map(|id| u64::from(id.get())),
        own: false,
        weapon: 0,
    }))
}

/// Follow the launches not reported yet: a launch is reported once two frames' places give its
/// velocity, or after [`MEASURE_FRAMES`] from `fallback` (the player's place and the camera's
/// direction). `place` reads where an entity is.
pub(crate) fn measure(
    local: &mut Local,
    frame: u64,
    now: Instant,
    place: impl Fn(u64) -> Option<[f32; 3]>,
    fallback: Option<([f32; 3], [f32; 3])>,
) -> Vec<Launch> {
    let mut out = Vec::new();
    for launch in local.launches.iter_mut().filter(|l| !l.reported) {
        let here = place(launch.entity).filter(|p| p.iter().all(|c| c.is_finite()));
        match (launch.first, here) {
            (None, Some(at)) => launch.first = Some((at, frame, now)),
            (Some((from, first_frame, then)), Some(at)) if frame > first_frame => {
                let elapsed = now
                    .saturating_duration_since(then)
                    .as_secs_f32()
                    .max(SHORTEST_MEASURE);
                let velocity = std::array::from_fn(|i| (at[i] - from[i]) / elapsed);
                if length(velocity).is_finite() {
                    launch.reported = true;
                    out.push(Launch {
                        id: launch.id,
                        weapon: launch.weapon,
                        at: from,
                        velocity,
                    });
                }
            }
            _ => {}
        }
        if !launch.reported
            && frame.saturating_sub(launch.seen_frame) >= MEASURE_FRAMES
            && let Some((origin, direction)) = fallback
        {
            launch.reported = true;
            out.push(Launch {
                id: launch.id,
                weapon: launch.weapon,
                at: launch.first.map_or(origin, |(at, _, _)| at),
                velocity: direction.map(|c| c * ASSUMED_SPEED),
            });
        }
    }
    // A launch that could be measured by no means is dropped.
    local.launches.retain(|l| {
        l.reported || frame.saturating_sub(l.seen_frame) < MEASURE_FRAMES * MEASURE_TRIES
    });
    out
}

/// From `crate::combat::hits`, once a frame: the hooks' explosion, fire and projectile events, with
/// the shared vehicles this game simulates by their address. Each claim is queued for the server
/// and recorded for telemetry.
pub(crate) fn observe(
    image: &Image,
    events: &[Event],
    local: u64,
    me: Option<PlayerId>,
    fallback: Option<([f32; 3], [f32; 3])>,
    vehicles: &BTreeMap<u64, EntityId>,
) {
    let place = |entity: u64| romevi_game::player::position_of(image, entity);
    let now = Instant::now();
    let frame = hooks::frame();
    let seen = sightings(events, local, place, vehicles);
    let Ok(mut kept) = LOCAL.lock() else {
        return;
    };
    let mut pending: Vec<Pending> = Vec::new();
    // Launches first: a detonation in the same frame then finds its launch.
    for sighting in &seen {
        if matches!(sighting, Sighting::Launch { .. }) {
            pending.extend(decide(&mut kept, &[*sighting], me, frame, now));
        }
    }
    let launches = measure(&mut kept, frame, now, place, fallback);
    let others: Vec<Sighting> = seen
        .into_iter()
        .filter(|s| !matches!(s, Sighting::Launch { .. }))
        .collect();
    pending.extend(launches.into_iter().map(Pending::Launch));
    pending.extend(decide(&mut kept, &others, me, frame, now));
    drop(kept);
    for claimed in pending {
        record_claim(&claimed);
        claim(claimed);
    }
}

/// A claim's vehicle as telemetry names it.
fn claimed_vehicle(vehicle: Option<u64>) -> Entity {
    vehicle.map_or(Entity::None, |id| Entity::Vehicle(id as u32))
}

fn record_claim(pending: &Pending) {
    let record = match *pending {
        Pending::Launch(launch) => Record::Action {
            action: telemetry::act::LAUNCH,
            weapon: launch.weapon,
            entity: Entity::None,
            arg: length(launch.velocity).round().clamp(0.0, MAX_SPEED) as i32,
        },
        Pending::Explosion(explosion) => Record::Action {
            action: telemetry::act::EXPLOSION,
            weapon: explosion.weapon,
            entity: claimed_vehicle(explosion.vehicle),
            arg: explosion.kind as i32,
        },
        Pending::Fire(fire) => Record::Action {
            action: telemetry::act::FIRE,
            weapon: fire.weapon,
            entity: claimed_vehicle(fire.vehicle),
            arg: burning_code(fire.on),
        },
        Pending::Burning(_) => return,
    };
    telemetry::record(record);
}

fn burning_code(on: Burning) -> i32 {
    match on {
        Burning::World => 0,
        Burning::Player => 1,
        Burning::Vehicle => 2,
        Burning::Other => 3,
    }
}
