// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game hooks (`romevi_game::hooks`) put to work for fights: which peds are stand-ins, what
//! the local player hit, and the server's damage orders let through.
//!
//! Installed at attach ([`install`]) unless `ROMEVI_GAME_HOOKS` is `0`. Then, each frame:
//!
//! - the stand-ins' addresses become the policy's stand-ins: they take no damage in this game and
//!   deal none (their shots are for show). The copies of shared vehicles this game does not
//!   simulate (`crate::world::vehicles`) become its vehicle copies: they take no damage and catch
//!   no fire here, their health being their simulating game's word, but still hit what they run
//!   into;
//! - the local player's shots (`CWeapon::Fire`) and the damage they did to stand-ins (the damage
//!   funnel) become [`fight::report`]s: the ray, the weapon, the player hit and the bone hit
//!   (the game's bone tag, from the damage's component reference). The amount the game computed
//!   is never sent; the server decides it, and names the body part from the bone;
//! - [`expect`] lets the damage of a server order through (`fight::tick` runs inside
//!   `hooks::ordered`, and a pass covers damage the game applies a little later);
//! - explosions, fires and projectile set-ups go to [`crate::combat::blasts`], which claims the
//!   ones that started here, naming the shared vehicles this game simulates by the server's id; the
//!   local player's explosion and fire damage is withheld, the server's to decide (phase 3).
//!
//! Shared peds (phase 4, `crate::world::peds`): the copies of those another game simulates are
//! stand-ins too; the damage the local player does to a shared ped, and the damage a ped this
//! game simulates does to the local player, a stand-in or a shared ped, is withheld and becomes
//! a report, the ped's naming it as its shooter (claimed by this game, which simulates it).
//!
//! Damage the local player takes from their own surroundings (a fall, drowning) stays the
//! game's.

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_game::hooks::{self, Event, Observe};
use romevi_game::image::Image;
use romevi_game::player;
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::packet::Hit;

use crate::combat::ammo;
use crate::combat::fight::{self, Report};
use crate::combat::markers;
use crate::game::local::Reading;

/// Frames a pass for an order's damage waits.
pub(crate) const PASS_FRAMES: u64 = 30;
/// Damages a pass lets through.
const PASS_DAMAGES: u32 = 4;
/// Shots or hits kept from one frame; more are dropped.
const PER_FRAME: usize = 32;
/// How far above a ped's position its weapon is, about its chest, in metres.
const CHEST_HEIGHT: f32 = 0.5;
/// A distance below this, in metres, has no direction.
const NO_LENGTH: f32 = 1e-3;
/// Names the game may give the weapon of explosion and fire damage (the previous game's, and
/// this build's naming of them). Which it uses is to be confirmed in the game; until then the
/// policy also withholds by timing (`Policy::blast_near`).
const BLAST_WEAPONS: [&str; 4] = [
    "WEAPON_EXPLOSION",
    "WEAPON_FIRE",
    "WEAPONSPEC_EXPLOSION",
    "WEAPONSPEC_FIRE",
];

/// The stand-ins and shared peds as last seen: address to the player's or the ped's server id.
pub(super) static STAND_INS: Mutex<BTreeMap<u64, u64>> = Mutex::new(BTreeMap::new());

/// Install the hooks with the fight's policy, and turn them on, but while the player's own story still
/// runs: there they pass every call on, unseen, until [`turn_on`]. From attach only.
pub(crate) fn install(image: &Image) {
    match hooks::install(image) {
        Ok(report) => {
            for (name, site) in &report.refused {
                tracing::warn!("game hook refused: {name} at +{site:#x}");
            }
            hooks::with_policy(|policy| {
                policy.observe = Observe::ALL;
                policy.harmless_stand_ins = true;
                policy.withhold_blasts = true;
                policy.blast_weapons = BLAST_WEAPONS
                    .iter()
                    .map(|name| romevi_natives::joaat(name))
                    .collect();
            });
            let on = !romevi_game::story::left_alone();
            hooks::enable(on);
            tracing::info!(
                "game hooks {}: {} patched, {} refused",
                if on {
                    "on"
                } else {
                    "in, and off until the story ends"
                },
                report.patched,
                report.refused.len()
            );
        }
        Err(error) => tracing::warn!("game hooks not installed: {error}"),
    }
}

/// The player's own story has ended for a server: the installed hooks act from now on.
pub(crate) fn turn_on() {
    if hooks::installed() {
        hooks::enable(true);
        tracing::info!("game hooks on");
    }
}

/// A shot of the local player's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shot {
    pub muzzle: Option<[f32; 3]>,
    pub end: Option<[f32; 3]>,
}

/// Damage the local player, or a shared ped this game simulates, did to another player's
/// stand-in, the local player or a shared ped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Struck {
    /// The player's server id, or the shared ped's.
    pub target: u64,
    /// The shared ped that did it, and where it was; none: the local player.
    pub shooter: Option<(EntityId, [f32; 3])>,
    pub weapon: u32,
    /// Where the one hit was.
    pub point: [f32; 3],
    /// The bone hit: the game's bone tag, read from the damage's component reference the way
    /// the game's own `GET_PED_LAST_DAMAGE_BONE` reads it (`hooks::decode::bone_of`); 0 when
    /// unknown.
    pub bone: u32,
}

/// Once a frame, inside the framework's script scope on the game's main thread, after what the
/// local player aims at (`combat::aim`). `me` is this player's server id.
///
/// # Safety
/// As `romevi_game::hooks::entity_address`, and the game's script scope (`Game::new`).
pub(crate) unsafe fn tick(image: &Image, reading: Option<&Reading>, me: Option<PlayerId>) {
    // SAFETY: the caller's promise; `game` lives for this call only.
    let game = unsafe { crate::game::Game::new(image) };
    super::aim::tick(&game, reading);
    if !hooks::installed() {
        return;
    }
    hooks::next_frame();
    let mut known: BTreeMap<u64, u64> = BTreeMap::new();
    let mut peds: BTreeMap<u64, EntityId> = BTreeMap::new();
    let mut ped_copies = Vec::new();
    let mut simulated: BTreeMap<u64, EntityId> = BTreeMap::new();
    let mut copies = Vec::new();
    // The copies read in place, under the registry's one lock.
    crate::world::registry::read_in_place((), |registry| {
        for (player, value) in registry.stand_ins() {
            // SAFETY: the caller's promise.
            if let Some(address) = unsafe { hooks::entity_address(image, value) } {
                known.insert(address, player.get());
            }
        }
        // Shared peds: the copies are stand-ins, the ones this game simulates its own to claim
        // for.
        for (id, guid, simulating) in registry.peds() {
            // SAFETY: the caller's promise.
            if let Some(address) = unsafe { hooks::entity_address(image, guid) } {
                if simulating {
                    peds.insert(address, id);
                } else {
                    ped_copies.push(address);
                }
                known.insert(address, u64::from(id.get()));
            }
        }
        // The shared vehicles' copies: the ones this game simulates are named in its claims,
        // the others are withheld from harm.
        for (id, guid, simulating) in registry.vehicles() {
            // SAFETY: the caller's promise.
            if let Some(address) = unsafe { hooks::entity_address(image, guid) } {
                if simulating {
                    simulated.insert(address, id);
                } else {
                    copies.push(address);
                }
            }
        }
    });
    let local = image.read_u64(image.at(player::LOCAL_PLAYER)).unwrap_or(0);
    set_policy(&known, &peds, copies);
    if let Some(me) = me
        && local != 0
    {
        known.insert(local, me.get());
    }
    let (shots, struck, blasts) = sort_events(image, &known, &peds, local, me);
    note_launches(&blasts, local);
    observe_blasts(image, &blasts, reading, local, me, &simulated);
    if let Ok(mut stand_ins) = STAND_INS.lock() {
        *stand_ins = known;
    }
    claim(image, &shots, &struck, reading);
}

/// This frame's shots and hits go to the server, and the local player's hits are marked.
fn claim(image: &Image, shots: &[Shot], struck: &[Struck], reading: Option<&Reading>) {
    for hit in struck.iter().filter(|hit| hit.shooter.is_none()) {
        markers::struck(image, PlayerId::new(hit.target));
    }
    let pull = pull_of(shots, reading);
    for mut report in reports(shots, struck, reading) {
        if report.shooter.is_none() {
            report.pull = pull;
        }
        fight::report(report);
    }
}

/// The pull of the trigger this frame's reports belong to: the shots of one frame are one, and a
/// hit that comes after its shot is the last one's.
fn pull_of(shots: &[Shot], reading: Option<&Reading>) -> u8 {
    match reading.map(|me| me.weapon).filter(|weapon| *weapon != 0) {
        Some(weapon) if !shots.is_empty() => ammo::pulled(weapon),
        _ => ammo::last_pull(),
    }
}

/// The projectiles among `events` that the local player (at `local`) launched or threw: each
/// spends a round.
fn note_launches(events: &[Event], local: u64) {
    for event in events {
        if let Event::Projectile(projectile) = event
            && local != 0
            && projectile.owner == local
        {
            ammo::launched(projectile.weapon);
        }
    }
}

/// The policy's stand-ins (the known peds but the shared peds this game simulates), the
/// shared vehicles' copies it withholds from harm, and the shared peds this game simulates.
pub(super) fn set_policy(
    known: &BTreeMap<u64, u64>,
    peds: &BTreeMap<u64, EntityId>,
    copies: Vec<u64>,
) {
    hooks::with_policy(|policy| {
        policy.set_stand_ins(
            known
                .keys()
                .copied()
                .filter(|address| !peds.contains_key(address)),
        );
        policy.set_vehicle_copies(copies);
        policy.set_simulated_peds(peds.keys().copied());
    });
}

/// This frame's events from the hooks: the local player's shots, the claimed damage to known
/// peds, and the explosions, fires and projectile set-ups.
fn sort_events(
    image: &Image,
    known: &BTreeMap<u64, u64>,
    peds: &BTreeMap<u64, EntityId>,
    local: u64,
    me: Option<PlayerId>,
) -> (Vec<Shot>, Vec<Struck>, Vec<Event>) {
    let (events, dropped) = hooks::drain();
    if dropped > 0 {
        tracing::debug!("game hooks: {dropped} events dropped");
    }
    let mut shots = Vec::new();
    let mut struck = Vec::new();
    let mut blasts = Vec::new();
    for event in events {
        match event {
            Event::Shot(shot) if local != 0 && shot.shooter == local => {
                if shots.len() < PER_FRAME {
                    shots.push(Shot {
                        muzzle: shot.muzzle,
                        end: shot.end,
                    });
                }
            }
            Event::Damage { damage, decision } if decision.claim => {
                let Some(&target) = known.get(&damage.victim.address) else {
                    continue;
                };
                let shooter = match peds.get(&damage.inflictor.address) {
                    Some(ped) => {
                        let Some(from) = player::pose_of(image, damage.inflictor.address) else {
                            continue;
                        };
                        Some((*ped, from.position))
                    }
                    None if damage.inflictor.address == local && target != me_id(me) => None,
                    None => continue,
                };
                let Some(pose) = player::pose_of(image, damage.victim.address) else {
                    continue;
                };
                let once = !struck.iter().any(|s: &Struck| {
                    s.target == target && s.shooter.map(|s| s.0) == shooter.map(|s| s.0)
                });
                if struck.len() < PER_FRAME && once {
                    struck.push(Struck {
                        target,
                        shooter,
                        weapon: damage.weapon,
                        point: pose.position,
                        bone: damage.bone.unwrap_or(0),
                    });
                }
            }
            Event::Explosion { .. } | Event::Fire { .. } | Event::Projectile(_) => {
                blasts.push(event);
            }
            _ => {}
        }
    }
    (shots, struck, blasts)
}

/// The explosions, fires and projectile set-ups to the blasts, which claim the ones that
/// started here.
fn observe_blasts(
    image: &Image,
    blasts: &[Event],
    reading: Option<&Reading>,
    local: u64,
    me: Option<PlayerId>,
    simulated: &BTreeMap<u64, EntityId>,
) {
    // A launch that could not be measured leaves from the player along the camera.
    let fallback = reading.and_then(|me| {
        let (_, direction) = me.camera?;
        let [x, y, z] = me.position;
        Some(([x, y, z + 1.0], direction))
    });
    crate::combat::blasts::observe(image, blasts, local, me, fallback, simulated);
}

fn me_id(me: Option<PlayerId>) -> u64 {
    me.map_or(0, PlayerId::get)
}

/// The reports for one frame's shots and hits. Each of the local player's hits goes with a shot
/// of the same frame, in order; a hit with no shot (a blow, or a shot the hook did not see) gets
/// its own report, from the player toward the one hit. A shared ped's hit is reported from where
/// the ped was, naming it.
pub(crate) fn reports(shots: &[Shot], struck: &[Struck], me: Option<&Reading>) -> Vec<Report> {
    let camera = me.and_then(|me| me.camera);
    let weapon = me.map_or(0, |me| me.weapon);
    let mut out = Vec::new();
    for hit in struck {
        let Some((ped, from)) = hit.shooter else {
            continue;
        };
        // From about the ped's chest, where its weapon is.
        let origin = [from[0], from[1], from[2] + CHEST_HEIGHT];
        let Some(direction) = unit(origin, hit.point) else {
            continue;
        };
        out.push(Report {
            weapon: hit.weapon,
            origin,
            direction,
            hit: Some(to_hit(hit)),
            shooter: Some(ped),
            pull: 0,
        });
    }
    let mut hits = struck.iter().filter(|hit| hit.shooter.is_none());
    for shot in shots {
        let origin = shot.muzzle.or(camera.map(|c| c.0));
        let direction = origin
            .zip(shot.end)
            .and_then(|(from, to)| unit(from, to))
            .or(camera.map(|c| c.1));
        let (Some(origin), Some(direction)) = (origin, direction) else {
            continue;
        };
        let hit = hits.next();
        out.push(Report {
            weapon: hit.map_or(weapon, |h| h.weapon),
            origin,
            direction,
            hit: hit.map(to_hit),
            shooter: None,
            pull: 0,
        });
    }
    for hit in hits {
        let origin = me.map_or(hit.point, |me| me.position);
        let Some(direction) = unit(origin, hit.point).or(camera.map(|c| c.1)) else {
            continue;
        };
        out.push(Report {
            weapon: hit.weapon,
            origin,
            direction,
            hit: Some(to_hit(hit)),
            shooter: None,
            pull: 0,
        });
    }
    out
}

fn to_hit(struck: &Struck) -> Hit {
    Hit {
        target: struck.target,
        point: struck.point,
        // The tag alone: the server names the body part from it.
        bone: struck.bone,
    }
}

fn unit(from: [f32; 3], to: [f32; 3]) -> Option<[f32; 3]> {
    let difference = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let length = (difference[0] * difference[0]
        + difference[1] * difference[1]
        + difference[2] * difference[2])
        .sqrt();
    (length.is_finite() && length > NO_LENGTH).then(|| {
        [
            difference[0] / length,
            difference[1] / length,
            difference[2] / length,
        ]
    })
}

/// A server damage order for `target` (a player, or a shared ped by its id) is about to be
/// carried out: let its damage through, even when the game applies it a few frames later. `me`
/// is this player's server id.
pub(crate) fn expect(image: &Image, target: PlayerId, me: Option<PlayerId>) {
    if !hooks::installed() {
        return;
    }
    let address = if Some(target) == me {
        image.read_u64(image.at(player::LOCAL_PLAYER)).unwrap_or(0)
    } else {
        STAND_INS
            .lock()
            .ok()
            .and_then(|stand_ins| {
                stand_ins
                    .iter()
                    .find(|(_, id)| **id == target.get())
                    .map(|(address, _)| *address)
            })
            .unwrap_or(0)
    };
    if address != 0 {
        let until = hooks::frame() + PASS_FRAMES;
        hooks::with_policy(|policy| policy.pass(address, PASS_DAMAGES, until));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> Reading {
        Reading {
            ped: serde_json::json!("000000000000000000000000000000A1"),
            position: [0.0, 0.0, 0.0],
            heading: 0.0,
            model: 0,
            velocity: [0.0; 3],
            gait: romevi_session::Gait::Still,
            flags: 0,
            ride: None,
            vehicle: None,
            weapon: 0x1B06_D571,
            health: 200,
            max_health: 200,
            camera: Some(([0.0, 0.0, 1.5], [0.0, 1.0, 0.0])),
            phone: romevi_session::phone::AWAY,
        }
    }

    /// `SKEL_Head`'s tag in this game.
    const SKEL_HEAD: u32 = 0x34C5_3E77;

    fn struck(player: u64, at: [f32; 3]) -> Struck {
        Struck {
            target: player,
            shooter: None,
            weapon: 0xA271_9263,
            point: at,
            bone: 0,
        }
    }

    #[test]
    fn a_shared_ped_s_hit_is_reported_from_the_ped_naming_it() {
        let me = me();
        let ped = EntityId::new(1_048_577).unwrap();
        let by_ped = Struck {
            target: 2,
            shooter: Some((ped, [0.0, 0.0, 0.5])),
            weapon: 0xA271_9263,
            point: [0.0, 10.0, 1.0],
            bone: SKEL_HEAD,
        };
        let shot = Shot {
            muzzle: Some([0.0, 0.0, 1.0]),
            end: Some([0.0, 10.0, 1.0]),
        };
        let out = reports(
            &[shot],
            &[by_ped, struck(1_048_578, [0.0, 5.0, 1.0])],
            Some(&me),
        );
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].shooter, Some(ped));
        assert_eq!(out[0].origin, [0.0, 0.0, 1.0]);
        assert_eq!(out[0].direction, [0.0, 1.0, 0.0]);
        assert_eq!(out[0].hit.map(|h| h.target), Some(2));
        assert_eq!(out[0].hit.map(|h| h.bone), Some(SKEL_HEAD));
        // The player's own hit, on a shared ped, goes with the player's shot.
        assert_eq!(out[1].shooter, None);
        assert_eq!(out[1].hit.map(|h| h.target), Some(1_048_578));
    }

    #[test]
    fn a_shot_carries_the_hit_it_made() {
        let shot = Shot {
            muzzle: Some([0.0, 0.0, 1.0]),
            end: Some([0.0, 10.0, 1.0]),
        };
        let me = me();
        let out = reports(&[shot, shot], &[struck(2, [0.0, 5.0, 1.0])], Some(&me));
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].origin, [0.0, 0.0, 1.0]);
        assert_eq!(out[0].direction, [0.0, 1.0, 0.0]);
        assert_eq!(out[0].weapon, 0xA271_9263, "the damage names the weapon");
        assert_eq!(out[0].hit.map(|h| h.target), Some(2));
        assert_eq!(out[1].hit, None);
        assert_eq!(
            out[1].weapon, 0x1B06_D571,
            "a miss names the weapon in hand"
        );
    }

    #[test]
    fn the_bone_hit_goes_with_the_hit_and_unknown_is_zero() {
        let me = me();
        let shot = Shot {
            muzzle: Some([0.0, 0.0, 1.0]),
            end: Some([0.0, 10.0, 1.0]),
        };
        let head = Struck {
            bone: SKEL_HEAD,
            ..struck(2, [0.0, 5.0, 1.0])
        };
        let out = reports(&[shot], &[head, struck(3, [3.0, 0.0, 0.0])], Some(&me));
        assert_eq!(out[0].hit.map(|h| (h.target, h.bone)), Some((2, SKEL_HEAD)));
        // A blow on a part the game did not name: bone 0.
        assert_eq!(out[1].hit.map(|h| (h.target, h.bone)), Some((3, 0)));
    }

    #[test]
    fn a_blow_is_reported_from_the_player_toward_the_stand_in() {
        let me = me();
        let out = reports(&[], &[struck(3, [3.0, 0.0, 0.0])], Some(&me));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].origin, [0.0, 0.0, 0.0]);
        assert_eq!(out[0].direction, [1.0, 0.0, 0.0]);
        assert_eq!(out[0].hit.map(|h| h.point), Some([3.0, 0.0, 0.0]));
    }

    #[test]
    fn a_shot_without_its_ends_uses_the_camera_and_nothing_without_either() {
        let me = me();
        let blind = Shot {
            muzzle: None,
            end: None,
        };
        let out = reports(&[blind], &[], Some(&me));
        assert_eq!(out[0].origin, [0.0, 0.0, 1.5]);
        assert_eq!(out[0].direction, [0.0, 1.0, 0.0]);
        assert!(reports(&[blind], &[], None).is_empty());
        // A hit on the spot where the player stands has no direction but the camera's.
        assert!(reports(&[], &[struck(2, [0.0; 3])], None).is_empty());
    }
}
