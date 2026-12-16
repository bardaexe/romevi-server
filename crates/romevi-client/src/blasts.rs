// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Explosions, projectiles and fire, this game's side (phase 3 of
//! `docs/design/SERVER-AUTHORITY.md`). The server decides (`romevi-server` `blasts.rs`); this
//! game claims what started in it, shows what the server orders, and never decides damage to
//! players.
//!
//! - **Claims.** The game hooks (`crate::hits`, with `ROMEVI_GAME_HOOKS`) see every explosion,
//!   fire and projectile set-up. [`observe`] turns the ones that started here into claims: an
//!   explosion that was not the server's order and not a stand-in's (`blast.explosion`), a
//!   launch of the local player's once its velocity is measured over two frames
//!   (`blast.projectile`), and a fire that is not spreading from one this game already has
//!   (`blast.fire`). A shared vehicle this game simulates is named by the server's id (its copy,
//!   `crate::world::vehicles`), and its explosion is always claimed (the others' copies cannot go off
//!   by themselves). The game shows its own at once; the session thread sends the claims with
//!   the server's time of what the game was showing.
//! - **Burning.** With the hooks, the local player's burning (`IS_ENTITY_ON_FIRE`) starting and
//!   stopping is told (`blast.burning`): the server burns them while it lasts, fire that spread
//!   here and it never heard of included. Once a session the game tells the server whether its
//!   hooks are on (`game.hooks`, [`hooks_status`]): without them its own fire damage to the
//!   player is not withheld, so the server adds none.
//! - **Orders** ([`tick`], inside `hooks::ordered`): `romevi:explosion` makes the explosion
//!   (owned by the blamed player's stand-in when there is one) and ends the copy of the
//!   projectile it detonates; `romevi:projectile` flies a copy from the thrower's stand-in;
//!   `romevi:fire` starts the fire on the player, the stand-in, the vehicle's copy or the
//!   ground. They harm no player here: the local player's explosion and fire damage is withheld
//!   (`Policy::withhold_blasts`), and the server orders it as `romevi:damage` (`crate::fight`).
//!   Without the hooks an ordered explosion is shown at no damage, and an ordered fire burns
//!   the local player by the game's own damage (the server then adds none).
//! - **Telemetry** records the launches, explosions and fires this game claims, the server's
//!   orders and its refusals (action and decision codes in `crate::telemetry`).

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use romevi_game::hooks::{self, Event, FireTarget, Verdict};
use romevi_game::image::Image;
use romevi_session::PlayerId;
use romevi_session::blast::{Burning, Explosion, Ignition, Launch};
use romevi_session::entity::EntityId;
use romevi_session::packet::ToServer;
use romevi_session::resource::Event as Pushed;
use serde_json::{Value, json};

use crate::game::Game;
use crate::telemetry::{self, Entity, Record};

const EXPLOSION: &str = "romevi:explosion";
const PROJECTILE: &str = "romevi:projectile";
const FIRE: &str = "romevi:fire";
const REFUSED: &str = "romevi:blastRefused";
/// Orders and claims kept between frames.
const KEPT: usize = 64;
/// Launches of the local player's followed at once; the oldest goes first.
const LAUNCHES: usize = 32;
/// A launch whose velocity is not measured after this many frames is reported from the camera.
const MEASURE_FRAMES: u64 = 10;
/// The speed assumed for a launch reported from the camera, in metres a second.
const ASSUMED_SPEED: f32 = 30.0;
/// A launch is forgotten this long after it left.
const LAUNCH_LIFE: Duration = Duration::from_secs(30);
/// An explosion or fire within this of one this game already has (ordered, claimed or a
/// stand-in's), and this soon after it, is its consequence: not claimed.
const SPREAD_REACH: f32 = 10.0;
const SPREAD_TIME: Duration = Duration::from_secs(20);
/// An explosion this near one this game already has, this soon, is the same one's chain.
const CHAIN_REACH: f32 = 5.0;
const CHAIN_TIME: Duration = Duration::from_secs(2);
/// Places kept for [`SPREAD_REACH`].
const KNOWN: usize = 128;
/// How far a copy is aimed.
const COPY_RANGE: f32 = 300.0;
/// A copy is forgotten this long after it left.
const COPY_LIFE: Duration = Duration::from_secs(15);

/// An order of the server's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Order {
    Explosion {
        kind: u32,
        at: [f32; 3],
        scale: f32,
        owner: Option<PlayerId>,
        weapon: u32,
        /// The server's id of the launch it ends; 0 for none.
        projectile: u64,
    },
    Projectile {
        id: u64,
        owner: PlayerId,
        weapon: u32,
        at: [f32; 3],
        velocity: [f32; 3],
    },
    Fire {
        at: [f32; 3],
        owner: Option<PlayerId>,
        player: Option<PlayerId>,
        /// A shared vehicle (its server id; 0 none).
        vehicle: u64,
        weapon: u32,
    },
    Refused {
        claim: Claim,
        code: u32,
    },
}

/// What kind of claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Claim {
    Explosion,
    Projectile,
    Fire,
}

/// A claim waiting for the session thread (an explosion without its `seen` yet).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pending {
    Explosion(Explosion),
    Launch(Launch),
    Fire(Ignition),
    /// The local player started (true) or stopped burning.
    Burning(bool),
}

static ORDERS: Mutex<VecDeque<Order>> = Mutex::new(VecDeque::new());
static CLAIMS: Mutex<VecDeque<Pending>> = Mutex::new(VecDeque::new());
static LOCAL: Mutex<Local> = Mutex::new(Local::new());
/// The server of this session was told whether the hooks are on.
static HOOKS_TOLD: AtomicBool = AtomicBool::new(false);
/// The local player burns, as last told.
static BURNING: AtomicBool = AtomicBool::new(false);

fn vec3(value: &Value) -> Option<[f32; 3]> {
    let array = value.as_array()?;
    if array.len() != 3 {
        return None;
    }
    let mut out = [0.0; 3];
    for (slot, v) in out.iter_mut().zip(array) {
        let v = v.as_f64()? as f32;
        if !v.is_finite() {
            return None;
        }
        *slot = v;
    }
    Some(out)
}

pub(crate) fn read(event: &Pushed) -> Option<Order> {
    let body = event.args.first()?;
    let id = |name: &str| {
        body.get(name)?
            .as_u64()
            .filter(|id| *id != 0)
            .map(PlayerId::new)
    };
    let whole = |name: &str| body.get(name).and_then(Value::as_u64).unwrap_or(0);
    let key = |name: &str| whole(name) as u32;
    match event.name.as_str() {
        EXPLOSION => Some(Order::Explosion {
            kind: key("kind"),
            at: vec3(body.get("at")?)?,
            scale: body
                .get("scale")
                .and_then(Value::as_f64)
                .map(|s| s as f32)
                .filter(|s| s.is_finite())
                .unwrap_or(1.0)
                .clamp(0.0, 4.0),
            owner: id("owner"),
            weapon: key("weapon"),
            projectile: whole("projectile"),
        }),
        PROJECTILE => Some(Order::Projectile {
            id: body.get("id")?.as_u64()?,
            owner: id("owner")?,
            weapon: key("weapon"),
            at: vec3(body.get("at")?)?,
            velocity: vec3(body.get("velocity")?)?,
        }),
        FIRE => Some(Order::Fire {
            at: vec3(body.get("at")?)?,
            owner: id("owner"),
            player: id("player"),
            vehicle: whole("vehicle"),
            weapon: key("weapon"),
        }),
        REFUSED => Some(Order::Refused {
            claim: match body.get("claim")?.as_str()? {
                "explosion" => Claim::Explosion,
                "projectile" => Claim::Projectile,
                "fire" => Claim::Fire,
                _ => return None,
            },
            code: key("code"),
        }),
        _ => None,
    }
}

/// From the session thread: the server's events of one turn.
pub(crate) fn orders(events: &[Pushed]) {
    let Ok(mut orders) = ORDERS.lock() else {
        return;
    };
    for order in events.iter().filter_map(read) {
        if orders.len() == KEPT {
            orders.pop_front();
        }
        orders.push_back(order);
    }
}

fn claim(pending: Pending) {
    if let Ok(mut claims) = CLAIMS.lock() {
        if claims.len() == KEPT {
            claims.pop_front();
        }
        claims.push_back(pending);
    }
}

/// For the session thread: the claims to send, in order, explosions stamped with `seen` (the
/// server's time of what the game shows now).
pub(crate) fn claims(seen: u32) -> Vec<ToServer> {
    CLAIMS
        .lock()
        .map(|mut claims| claims.drain(..).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|pending| match pending {
            Pending::Explosion(explosion) => ToServer::Explosion(Explosion { seen, ..explosion }),
            Pending::Launch(launch) => ToServer::Projectile(launch),
            Pending::Fire(fire) => ToServer::Fire(fire),
            Pending::Burning(burning) => ToServer::Burning { burning },
        })
        .collect()
}

/// For the session thread: once a session, whether this game's hooks are on (`game.hooks`).
pub(crate) fn hooks_status() -> Option<ToServer> {
    (!HOOKS_TOLD.swap(true, Ordering::AcqRel)).then(|| ToServer::Hooks {
        on: hooks::installed(),
    })
}

/// The session ended: that server's orders, this game's claims to it, and what was kept of
/// both, are void.
pub(crate) fn clear() {
    if let Ok(mut orders) = ORDERS.lock() {
        orders.clear();
    }
    if let Ok(mut claims) = CLAIMS.lock() {
        claims.clear();
    }
    if let Ok(mut local) = LOCAL.lock() {
        *local = Local::new();
    }
    HOOKS_TOLD.store(false, Ordering::Release);
    BURNING.store(false, Ordering::Release);
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn length(v: [f32; 3]) -> f32 {
    distance(v, [0.0; 3])
}

/// A launch of the local player's, followed until it is reported and then until it detonates.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Followed {
    id: u32,
    entity: u64,
    component: u64,
    weapon: u32,
    seen_frame: u64,
    /// The first place read, its frame and when.
    first: Option<([f32; 3], u64, Instant)>,
    reported: bool,
    left: Instant,
}

/// A copy of another player's projectile, flying here.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Flying {
    id: u64,
    owner: PlayerId,
    at: [f32; 3],
    velocity: [f32; 3],
    left: Instant,
}

impl Flying {
    fn now_at(&self, now: Instant) -> [f32; 3] {
        let t = now.saturating_duration_since(self.left).as_secs_f32();
        std::array::from_fn(|i| self.at[i] + self.velocity[i] * t)
    }
}

/// What this game keeps between frames.
#[derive(Debug)]
pub(crate) struct Local {
    next_launch: u32,
    launches: Vec<Followed>,
    /// Places of explosions and fires this game has, with when.
    known: VecDeque<([f32; 3], Instant, bool)>,
    copies: Vec<Flying>,
}

impl Local {
    const fn new() -> Self {
        Self {
            next_launch: 0,
            launches: Vec::new(),
            known: VecDeque::new(),
            copies: Vec::new(),
        }
    }

    fn remember(&mut self, at: [f32; 3], explosion: bool, now: Instant) {
        if self.known.len() == KNOWN {
            self.known.pop_front();
        }
        self.known.push_back((at, now, explosion));
    }

    /// Whether `at` is the consequence of something this game has: a fire spreading, or an
    /// explosion's chain (`explosion`: only explosions near and recent count), or a copy's.
    fn consequence(&self, at: [f32; 3], explosion: bool, now: Instant) -> bool {
        let (reach, time) = if explosion {
            (CHAIN_REACH, CHAIN_TIME)
        } else {
            (SPREAD_REACH, SPREAD_TIME)
        };
        self.known.iter().any(|(place, when, _)| {
            now.saturating_duration_since(*when) <= time && distance(*place, at) <= reach
        }) || self
            .copies
            .iter()
            .any(|copy| distance(copy.now_at(now), at) <= SPREAD_REACH)
    }

    fn expire(&mut self, now: Instant) {
        self.launches
            .retain(|l| now.saturating_duration_since(l.left) < LAUNCH_LIFE);
        self.copies
            .retain(|c| now.saturating_duration_since(c.left) < COPY_LIFE);
        while self
            .known
            .front()
            .is_some_and(|(_, when, _)| now.saturating_duration_since(*when) > SPREAD_TIME)
        {
            self.known.pop_front();
        }
    }
}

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
        match *sighting {
            Sighting::Launch {
                entity,
                component,
                weapon,
            } => {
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
            Sighting::Explosion {
                kind,
                at,
                scale,
                own,
                projectile,
                source,
                foreign,
                vehicle,
            } => {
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
                    continue;
                }
                out.push(Pending::Explosion(Explosion {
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
                }));
            }
            Sighting::Fire {
                at,
                on,
                me: mine,
                foreign,
                vehicle,
            } => {
                let Some(at) = at.filter(|at| at.iter().all(|c| c.is_finite())) else {
                    continue;
                };
                let spreading = local.consequence(at, false, now);
                local.remember(at, false, now);
                if foreign || spreading {
                    continue;
                }
                out.push(Pending::Fire(Ignition {
                    at,
                    on,
                    player: if mine { me.map(PlayerId::get) } else { None },
                    vehicle: vehicle.map(|id| u64::from(id.get())),
                    own: false,
                    weapon: 0,
                }));
            }
        }
    }
    out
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
                let dt = now.saturating_duration_since(then).as_secs_f32().max(1e-3);
                let velocity = std::array::from_fn(|i| (at[i] - from[i]) / dt);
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
    local
        .launches
        .retain(|l| l.reported || frame.saturating_sub(l.seen_frame) < MEASURE_FRAMES * 3);
    out
}

/// From `crate::hits`, once a frame: the hooks' explosion, fire and projectile events, with the
/// shared vehicles this game simulates by their address. Each claim is queued for the server and
/// recorded for telemetry.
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
            arg: length(launch.velocity).round().clamp(0.0, 10_000.0) as i32,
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

fn vector(v: [f32; 3]) -> Value {
    json!({"x": v[0], "y": v[1], "z": v[2]})
}

fn entity_of(player: Option<PlayerId>) -> Entity {
    player.map_or(Entity::None, Entity::Player)
}

/// Carry the server's blast orders out; once a frame, inside `hooks::ordered`. `me` is this
/// player's server id.
pub(crate) fn tick(game: &Game, me: Option<PlayerId>) {
    // The local player burning: the game's own burn damage to them is the server's to decide,
    // and the server is told when it starts and stops.
    if hooks::installed() {
        let burning = game
            .ped()
            .is_some_and(|ped| game.bool("IS_ENTITY_ON_FIRE", &[ped]));
        if burning {
            let until = hooks::frame() + 10;
            hooks::with_policy(|policy| policy.blast_near(until));
        }
        if BURNING.swap(burning, Ordering::AcqRel) != burning {
            claim(Pending::Burning(burning));
        }
    }
    let batch: Vec<Order> = match ORDERS.lock() {
        Ok(mut orders) => orders.drain(..).collect(),
        Err(_) => return,
    };
    let now = Instant::now();
    for order in batch {
        match order {
            Order::Explosion {
                kind,
                at,
                scale,
                owner,
                weapon,
                projectile,
            } => {
                explode(game, kind, at, scale, owner, projectile, now);
                telemetry::record(Record::Decision {
                    decision: telemetry::decision::EXPLOSION,
                    entity: entity_of(owner),
                    weapon,
                    value: scale,
                    code: kind,
                });
            }
            Order::Projectile {
                id,
                owner,
                weapon,
                at,
                velocity,
            } => {
                fly(game, id, owner, weapon, at, velocity, now);
                telemetry::record(Record::Decision {
                    decision: telemetry::decision::PROJECTILE,
                    entity: Entity::Player(owner),
                    weapon,
                    value: length(velocity),
                    code: 0,
                });
            }
            Order::Fire {
                at,
                owner,
                player,
                vehicle,
                weapon,
            } => {
                ignite(game, at, player, EntityId::new(vehicle), me, now);
                telemetry::record(Record::Decision {
                    decision: telemetry::decision::FIRE,
                    entity: entity_of(player.or(owner)),
                    weapon,
                    value: 0.0,
                    code: match (player, vehicle) {
                        (Some(_), _) => 1,
                        (None, 1..) => 2,
                        (None, 0) => 0,
                    },
                });
            }
            Order::Refused { claim, code } => telemetry::record(Record::Decision {
                decision: match claim {
                    Claim::Explosion => telemetry::decision::EXPLOSION_REFUSED,
                    Claim::Projectile => telemetry::decision::PROJECTILE_REFUSED,
                    Claim::Fire => telemetry::decision::FIRE_REFUSED,
                },
                entity: Entity::None,
                weapon: 0,
                value: 0.0,
                code,
            }),
        }
    }
}

/// The natives' arguments for an ordered explosion: owned by `owner`'s stand-in when given.
pub(crate) fn explosion_args(
    owner: Option<&Value>,
    kind: u32,
    at: [f32; 3],
    scale: f32,
) -> (&'static str, Vec<Value>) {
    let tail = [
        json!(kind),
        json!(scale),
        json!(true),
        json!(false),
        json!(1.0),
    ];
    match owner {
        Some(owner) => (
            "ADD_OWNED_EXPLOSION",
            [owner.clone(), vector(at)]
                .into_iter()
                .chain(tail)
                .collect(),
        ),
        None => (
            "ADD_EXPLOSION",
            [vector(at)].into_iter().chain(tail).collect(),
        ),
    }
}

/// The natives' arguments for a copy of a launch, from `owner` (its stand-in).
pub(crate) fn copy_args(
    owner: &Value,
    weapon: u32,
    at: [f32; 3],
    velocity: [f32; 3],
) -> Vec<Value> {
    let speed = length(velocity);
    let unit = if speed > 1e-3 {
        velocity.map(|c| c / speed)
    } else {
        [0.0, 0.0, 1.0]
    };
    let end: [f32; 3] = std::array::from_fn(|i| at[i] + unit[i] * COPY_RANGE);
    vec![
        vector(at),
        vector(end),
        json!(0),
        json!(true),
        json!(weapon),
        owner.clone(),
        json!(false),
        json!(speed.max(1.0)),
        json!(false),
    ]
}

fn explode(
    game: &Game,
    kind: u32,
    at: [f32; 3],
    scale: f32,
    owner: Option<PlayerId>,
    projectile: u64,
    now: Instant,
) {
    let stand_in = owner
        .and_then(crate::world::registry::stand_in)
        .map(crate::game::entity);
    // Without the hooks the local player's share of it could not be withheld: it is only shown,
    // and the server's damage orders are all the harm it does.
    let scale = if hooks::installed() { scale } else { 0.0 };
    let (native, args) = explosion_args(stand_in.as_ref(), kind, at, scale);
    game.run(native, &args);
    let Ok(mut local) = LOCAL.lock() else {
        return;
    };
    local.remember(at, true, now);
    if projectile == 0 {
        return;
    }
    // The copy it detonates goes; the thrower's other copies, if any, fly on.
    let Some(i) = local.copies.iter().position(|c| c.id == projectile) else {
        return;
    };
    let copy = local.copies.remove(i);
    let others = local.copies.iter().any(|c| c.owner == copy.owner);
    drop(local);
    if !others && let Some(stand_in) = crate::world::registry::stand_in(copy.owner) {
        game.run(
            "_REMOVE_ALL_PROJECTILES_OWNED_BY_PED",
            &[crate::game::entity(stand_in)],
        );
    }
}

fn fly(
    game: &Game,
    id: u64,
    owner: PlayerId,
    weapon: u32,
    at: [f32; 3],
    velocity: [f32; 3],
    now: Instant,
) {
    // Only from the thrower's stand-in: a copy with no owner here could not be told from a
    // projectile of this game's own, and its blast would be claimed.
    let Some(stand_in) = crate::world::registry::stand_in(owner) else {
        return;
    };
    game.run(
        "SHOOT_SINGLE_BULLET_BETWEEN_COORDS",
        &copy_args(&crate::game::entity(stand_in), weapon, at, velocity),
    );
    if let Ok(mut local) = LOCAL.lock() {
        if local.copies.len() == LAUNCHES {
            local.copies.remove(0);
        }
        local.copies.push(Flying {
            id,
            owner,
            at,
            velocity,
            left: now,
        });
    }
}

fn ignite(
    game: &Game,
    at: [f32; 3],
    player: Option<PlayerId>,
    vehicle: Option<EntityId>,
    me: Option<PlayerId>,
    now: Instant,
) {
    let entity = match (player, vehicle) {
        (Some(player), _) if Some(player) == me => game.ped(),
        (Some(player), _) => crate::world::registry::stand_in(player).map(crate::game::entity),
        (None, Some(vehicle)) => crate::world::registry::vehicle(vehicle).map(crate::game::entity),
        (None, None) => None,
    };
    match entity {
        Some(entity) => {
            game.run(
                "START_ENTITY_FIRE",
                &[entity, json!(1.0), json!(0), json!(0)],
            );
        }
        // Burning players not shown here burn nowhere; a shared vehicle this game has no copy
        // of burns where it is said to be.
        None if player.is_none() => {
            game.run(
                "START_SCRIPT_FIRE",
                &[vector(at), json!(1.0), json!(""), json!(1.0), json!(0)],
            );
        }
        None => {}
    }
    if let Ok(mut local) = LOCAL.lock() {
        local.remember(at, false, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_game::hooks::{Explosion as Seen, Fire as Burnt, Projectile};

    const ME: u64 = 0x1000;
    const ROCKET: u64 = 0x5000;
    const CAR: u64 = 0x6000;

    fn none() -> BTreeMap<u64, EntityId> {
        BTreeMap::new()
    }

    fn boom(owner: u64, projectile: u64, at: [f32; 3]) -> Event {
        Event::Explosion {
            explosion: Seen {
                args: 1,
                kind: 4,
                position: at,
                source: 0,
                owner,
                damage_scale: 1.0,
                camera_shake: 1.0,
                audible: true,
                invisible: false,
                projectile,
            },
            verdict: Verdict::Allow,
            ordered: false,
        }
    }

    fn fire(at: [f32; 3]) -> Event {
        Event::Fire {
            fire: Burnt {
                params: 1,
                target: FireTarget::World,
                entity: 0,
                position: Some(at),
            },
            verdict: Verdict::Allow,
            ordered: false,
        }
    }

    #[test]
    fn the_server_s_blast_orders_are_read_and_anything_else_is_not() {
        let order = |name: &str, body: Value| read(&Pushed::new(name, vec![body]).unwrap());
        assert_eq!(
            order(
                EXPLOSION,
                json!({"kind": 4, "at": [1.0, 2.0, 3.0], "scale": 1.0, "owner": 2,
                    "weapon": 7, "projectile": 9, "vehicle": 0})
            ),
            Some(Order::Explosion {
                kind: 4,
                at: [1.0, 2.0, 3.0],
                scale: 1.0,
                owner: Some(PlayerId::new(2)),
                weapon: 7,
                projectile: 9,
            })
        );
        assert!(matches!(
            order(
                EXPLOSION,
                json!({"kind": 7, "at": [1, 2, 3], "scale": 1e9, "owner": 0})
            ),
            Some(Order::Explosion {
                owner: None,
                scale: 4.0,
                ..
            })
        ));
        assert_eq!(
            order(
                PROJECTILE,
                json!({"id": 3, "owner": 2, "weapon": 7, "at": [0, 0, 1], "velocity": [40, 0, 0]})
            ),
            Some(Order::Projectile {
                id: 3,
                owner: PlayerId::new(2),
                weapon: 7,
                at: [0.0, 0.0, 1.0],
                velocity: [40.0, 0.0, 0.0],
            })
        );
        assert_eq!(
            order(
                FIRE,
                json!({"at": [5, 5, 5], "owner": 0, "player": 2, "vehicle": 0, "weapon": 0})
            ),
            Some(Order::Fire {
                at: [5.0, 5.0, 5.0],
                owner: None,
                player: Some(PlayerId::new(2)),
                vehicle: 0,
                weapon: 0,
            })
        );
        assert_eq!(
            order(REFUSED, json!({"claim": "projectile", "code": 3, "id": 1})),
            Some(Order::Refused {
                claim: Claim::Projectile,
                code: 3
            })
        );
        for (name, body) in [
            (EXPLOSION, json!({"kind": 4})),
            (EXPLOSION, json!({"kind": 4, "at": [1, 2]})),
            (
                PROJECTILE,
                json!({"id": 3, "owner": 0, "at": [0, 0, 0], "velocity": [0, 0, 0]}),
            ),
            (REFUSED, json!({"claim": "weather", "code": 1})),
            ("romevi:damage", json!({"target": 2})),
        ] {
            assert_eq!(order(name, body), None, "{name}");
        }
    }

    #[test]
    fn an_explosion_of_this_game_s_is_claimed_and_its_chain_is_not() {
        let mut local = Local::new();
        let now = Instant::now();
        let me = Some(PlayerId::new(1));
        let seen = sightings(
            &[boom(ME, 0, [10.0, 0.0, 0.0]), boom(0, 0, [12.0, 0.0, 0.0])],
            ME,
            |_| None,
            &none(),
        );
        let claims = decide(&mut local, &seen, me, 1, now);
        // The player's own; the second, 2 m from it at once, is its chain (a car it set off).
        assert_eq!(claims.len(), 1);
        let Pending::Explosion(claimed) = claims[0] else {
            panic!("{claims:?}");
        };
        assert!(claimed.own);
        assert_eq!(claimed.at, [10.0, 0.0, 0.0]);
        // Later, a car going off by itself there is its own explosion, nobody's.
        let later = now + CHAIN_TIME + Duration::from_millis(1);
        let claims = decide(
            &mut local,
            &sightings(&[boom(0, 0, [12.0, 0.0, 0.0])], ME, |_| None, &none()),
            me,
            2,
            later,
        );
        assert!(matches!(
            claims.as_slice(),
            [Pending::Explosion(Explosion { own: false, .. })]
        ));
        // The server's orders and stand-ins' blasts are not claimed.
        let mut ordered = boom(0, 0, [500.0, 0.0, 0.0]);
        if let Event::Explosion { ordered: o, .. } = &mut ordered {
            *o = true;
        }
        let mut blocked = boom(0x2000, 0, [600.0, 0.0, 0.0]);
        if let Event::Explosion { verdict, .. } = &mut blocked {
            *verdict = Verdict::Block;
        }
        assert!(
            decide(
                &mut local,
                &sightings(&[ordered, blocked], ME, |_| None, &none()),
                me,
                3,
                later
            )
            .is_empty()
        );
    }

    #[test]
    fn a_launch_is_measured_over_two_frames_and_its_detonation_names_it() {
        let mut local = Local::new();
        let start = Instant::now();
        let me = Some(PlayerId::new(1));
        let launch = Event::Projectile(Projectile {
            component: 0x7000,
            entity: ROCKET,
            owner: ME,
            weapon: 0x9C77_67FE,
        });
        let seen = sightings(&[launch], ME, |_| None, &none());
        assert!(decide(&mut local, &seen, me, 1, start).is_empty());
        // Frame 2: its first place; frame 3, 100 ms later, 4 m on.
        assert!(measure(&mut local, 2, start, |_| Some([0.0, 0.0, 1.0]), None).is_empty());
        let later = start + Duration::from_millis(100);
        let reported = measure(&mut local, 3, later, |_| Some([4.0, 0.0, 1.0]), None);
        assert_eq!(reported.len(), 1);
        assert_eq!(reported[0].at, [0.0, 0.0, 1.0]);
        assert!((reported[0].velocity[0] - 40.0).abs() < 0.01);
        assert_eq!(reported[0].weapon, 0x9C77_67FE);
        // Its detonation, blamed on nobody in the game's eyes, is the player's and names it.
        let claims = decide(
            &mut local,
            &sightings(&[boom(0, ROCKET, [80.0, 0.0, 1.0])], ME, |_| None, &none()),
            me,
            40,
            later,
        );
        assert!(matches!(
            claims.as_slice(),
            [Pending::Explosion(Explosion {
                own: true,
                projectile: Some(id),
                weapon: 0x9C77_67FE,
                ..
            })] if *id == reported[0].id
        ));
        // A launch never seen to move is reported from the camera after a while.
        let other = Event::Projectile(Projectile {
            component: 0x7100,
            entity: 0x5100,
            owner: ME,
            weapon: 1,
        });
        decide(
            &mut local,
            &sightings(&[other], ME, |_| None, &none()),
            me,
            50,
            later,
        );
        let camera = Some(([0.0, 0.0, 1.5], [0.0, 1.0, 0.0]));
        assert!(measure(&mut local, 55, later, |_| None, camera).is_empty());
        let assumed = measure(&mut local, 60, later, |_| None, camera);
        assert_eq!(assumed.len(), 1);
        assert_eq!(assumed[0].velocity, [0.0, ASSUMED_SPEED, 0.0]);
        // Another player's projectile is not followed.
        let theirs = Event::Projectile(Projectile {
            component: 1,
            entity: 2,
            owner: 0x2000,
            weapon: 1,
        });
        assert!(sightings(&[theirs], ME, |_| None, &none()).is_empty());
    }

    #[test]
    fn a_new_fire_is_claimed_and_the_fire_spreading_from_it_is_not() {
        let mut local = Local::new();
        let now = Instant::now();
        let me = Some(PlayerId::new(1));
        let claims = decide(
            &mut local,
            &sightings(&[fire([0.0; 3])], ME, |_| None, &none()),
            me,
            1,
            now,
        );
        assert!(matches!(
            claims.as_slice(),
            [Pending::Fire(Ignition {
                on: Burning::World,
                ..
            })]
        ));
        // Spreading: 6 m on, then 6 m further, never claimed.
        for x in [6.0, 12.0] {
            let claims = decide(
                &mut local,
                &sightings(&[fire([x, 0.0, 0.0])], ME, |_| None, &none()),
                me,
                2,
                now + Duration::from_secs(3),
            );
            assert!(claims.is_empty(), "{x}");
        }
        // The local player catching fire on their own, far from any: on themselves.
        let on_me = Event::Fire {
            fire: Burnt {
                params: 1,
                target: FireTarget::Ped,
                entity: ME,
                position: None,
            },
            verdict: Verdict::Allow,
            ordered: false,
        };
        let claims = decide(
            &mut local,
            &sightings(&[on_me], ME, |_| Some([100.0, 0.0, 0.0]), &none()),
            me,
            3,
            now,
        );
        assert!(matches!(
            claims.as_slice(),
            [Pending::Fire(Ignition {
                on: Burning::Player,
                player: Some(1),
                ..
            })]
        ));
        // A fire near a copy of another player's projectile is the copy's.
        local.copies.push(Flying {
            id: 1,
            owner: PlayerId::new(2),
            at: [500.0, 0.0, 0.0],
            velocity: [10.0, 0.0, 0.0],
            left: now,
        });
        assert!(
            decide(
                &mut local,
                &sightings(&[fire([510.0, 0.0, 0.0])], ME, |_| None, &none()),
                me,
                4,
                now + Duration::from_secs(1),
            )
            .is_empty()
        );
    }

    #[test]
    fn a_shared_vehicle_this_game_simulates_is_named_and_always_claimed() {
        let mut local = Local::new();
        let now = Instant::now();
        let me = Some(PlayerId::new(1));
        let car = EntityId::new(1 << 20).unwrap();
        let simulated = BTreeMap::from([(CAR, car)]);
        // A grenade of the player's, and the shared car beside it going off at once: not its
        // chain, but the car's own explosion, naming it.
        let mut went_off = boom(0, 0, [11.0, 0.0, 0.0]);
        if let Event::Explosion { explosion, .. } = &mut went_off {
            explosion.source = CAR;
            explosion.kind = 7;
        }
        let seen = sightings(
            &[boom(ME, 0, [10.0, 0.0, 0.0]), went_off],
            ME,
            |_| None,
            &simulated,
        );
        let claims = decide(&mut local, &seen, me, 1, now);
        assert!(matches!(
            claims.as_slice(),
            [
                Pending::Explosion(Explosion { vehicle: None, .. }),
                Pending::Explosion(Explosion {
                    kind: 7,
                    vehicle: Some(id),
                    own: false,
                    ..
                }),
            ] if *id == u64::from(car.get())
        ));
        // A car this game does not simulate (another's copy) is not named.
        assert!(matches!(
            sightings(&[went_off], ME, |_| None, &none()).as_slice(),
            [Sighting::Explosion { vehicle: None, .. }]
        ));
        // Fire on the car: on a shared vehicle, by its id; on any other, this game's own.
        let on = |entity: u64| Event::Fire {
            fire: Burnt {
                params: 1,
                target: FireTarget::Vehicle,
                entity,
                position: None,
            },
            verdict: Verdict::Allow,
            ordered: false,
        };
        let claims = decide(
            &mut local,
            &sightings(&[on(CAR)], ME, |_| Some([300.0, 0.0, 0.0]), &simulated),
            me,
            2,
            now,
        );
        assert!(matches!(
            claims.as_slice(),
            [Pending::Fire(Ignition {
                on: Burning::Vehicle,
                vehicle: Some(id),
                ..
            })] if *id == u64::from(car.get())
        ));
        let claims = decide(
            &mut local,
            &sightings(&[on(0x6100)], ME, |_| Some([600.0, 0.0, 0.0]), &simulated),
            me,
            3,
            now,
        );
        assert!(matches!(
            claims.as_slice(),
            [Pending::Fire(Ignition {
                on: Burning::Other,
                vehicle: None,
                ..
            })]
        ));
    }

    #[test]
    fn claims_go_out_in_order_with_the_time_of_what_the_game_showed() {
        clear();
        claim(Pending::Launch(Launch {
            id: 1,
            weapon: 7,
            at: [0.0; 3],
            velocity: [1.0, 0.0, 0.0],
        }));
        claim(Pending::Explosion(Explosion {
            seen: 0,
            kind: 4,
            at: [1.0; 3],
            scale: 1.0,
            own: true,
            weapon: 7,
            projectile: Some(1),
            vehicle: None,
        }));
        claim(Pending::Burning(true));
        let sent = claims(4321);
        assert!(matches!(
            sent.as_slice(),
            [
                ToServer::Projectile(Launch { id: 1, .. }),
                ToServer::Explosion(Explosion { seen: 4321, .. }),
                ToServer::Burning { burning: true },
            ]
        ));
        assert!(claims(1).is_empty());
        // Whether the hooks are on is told once a session.
        assert_eq!(hooks_status(), Some(ToServer::Hooks { on: false }));
        assert_eq!(hooks_status(), None);
        clear();
        assert!(hooks_status().is_some());
    }

    #[test]
    fn the_natives_the_orders_call_take_these_arguments() {
        let table = romevi_session::natives::table();
        let check = |name: &str, args: &[Value]| {
            let native = table.find(name).unwrap_or_else(|| panic!("{name}"));
            romevi_session::natives::prepare(native, args)
                .unwrap_or_else(|error| panic!("{name}: {error}"));
        };
        let ped = crate::game::entity(0xA1);
        let (name, args) = explosion_args(Some(&ped), 4, [1.0, 2.0, 3.0], 1.0);
        check(name, &args);
        assert_eq!(name, "ADD_OWNED_EXPLOSION");
        let (name, args) = explosion_args(None, 4, [1.0, 2.0, 3.0], 1.0);
        check(name, &args);
        check(
            "SHOOT_SINGLE_BULLET_BETWEEN_COORDS",
            &copy_args(&ped, 7, [0.0; 3], [40.0, 0.0, 0.0]),
        );
        check(
            "START_ENTITY_FIRE",
            &[ped.clone(), json!(1.0), json!(0), json!(0)],
        );
        check(
            "START_SCRIPT_FIRE",
            &[
                vector([1.0; 3]),
                json!(1.0),
                json!(""),
                json!(1.0),
                json!(0),
            ],
        );
        check(
            "_REMOVE_ALL_PROJECTILES_OWNED_BY_PED",
            std::slice::from_ref(&ped),
        );
        check("IS_ENTITY_ON_FIRE", std::slice::from_ref(&ped));
        check("EXPLODE_VEHICLE", &[ped, json!(false), json!(true)]);
        // The copy flies the way the launch went, at its speed.
        let args = copy_args(&crate::game::entity(1), 7, [0.0; 3], [0.0, 30.0, 40.0]);
        assert_eq!(args[1], vector([0.0, COPY_RANGE * 0.6, COPY_RANGE * 0.8]));
        assert_eq!(args[7], json!(50.0));
    }
}
