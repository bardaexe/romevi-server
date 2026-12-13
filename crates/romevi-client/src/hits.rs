//! The game hooks (`romevi_game::hooks`) put to work for fights: which peds are stand-ins, what
//! the local player hit, and the server's damage orders let through.
//!
//! Installed only when `ROMEVI_GAME_HOOKS` is `1` ([`install`], at attach). Then, each frame:
//!
//! - the stand-ins' addresses become the policy's stand-ins: they take no damage in this game
//!   and deal none (their shots are for show). The copies of shared vehicles this game does not
//!   simulate (`crate::vehicles`) become its vehicle copies: they take no damage and catch no
//!   fire here, their health being their simulating game's word, but still hit what they run
//!   into;
//! - the local player's shots (`CWeapon::Fire`) and the damage they did to stand-ins (the damage
//!   funnel) become [`fight::report`]s: the ray, the weapon and the player hit. The amount the
//!   game computed is never sent; the server decides it;
//! - [`expect`] lets the damage of a server order through (`fight::tick` runs inside
//!   `hooks::ordered`, and a pass covers damage the game applies a little later);
//! - explosions, fires and projectile set-ups go to [`crate::blasts`], which claims the ones
//!   that started here, naming the shared vehicles this game simulates by the server's id; the
//!   local player's explosion and fire damage is withheld, the server's to decide (phase 3).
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

use crate::fight::{self, Report};
use crate::local::Reading;

/// Frames a pass for an order's damage waits.
const PASS_FRAMES: u64 = 30;
/// Damages a pass lets through.
const PASS_DAMAGES: u32 = 4;
/// Shots or hits kept from one frame; more are dropped.
const PER_FRAME: usize = 32;
/// Names the game may give the weapon of explosion and fire damage (the previous game's, and
/// this build's naming of them). Which it uses is to be confirmed in the game; until then the
/// policy also withholds by timing (`Policy::blast_near`).
const BLAST_WEAPONS: [&str; 4] = [
    "WEAPON_EXPLOSION",
    "WEAPON_FIRE",
    "WEAPONSPEC_EXPLOSION",
    "WEAPONSPEC_FIRE",
];

/// The stand-ins as last seen: address to player.
static STAND_INS: Mutex<BTreeMap<u64, PlayerId>> = Mutex::new(BTreeMap::new());

/// Install and turn on the hooks, with the fight's policy. From attach only.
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
                    .map(|name| romevi_session::natives::joaat(name))
                    .collect();
            });
            hooks::enable(true);
            tracing::info!(
                "game hooks on: {} patched, {} refused",
                report.patched,
                report.refused.len()
            );
        }
        Err(error) => tracing::warn!("game hooks not installed: {error}"),
    }
}

/// A shot of the local player's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shot {
    pub muzzle: Option<[f32; 3]>,
    pub end: Option<[f32; 3]>,
}

/// Damage the local player did to another player's stand-in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Struck {
    pub player: PlayerId,
    pub weapon: u32,
    /// Where the stand-in was.
    pub point: [f32; 3],
}

/// Once a frame, inside the framework's script scope on the game's main thread. `me` is this
/// player's server id.
///
/// # Safety
/// As `romevi_game::hooks::entity_address`.
pub(crate) unsafe fn tick(image: &Image, reading: Option<&Reading>, me: Option<PlayerId>) {
    if !hooks::installed() {
        return;
    }
    hooks::next_frame();
    let mut known = BTreeMap::new();
    for (player, value) in crate::others::live() {
        // SAFETY: the caller's promise.
        if let Some(address) = unsafe { hooks::entity_address(image, value) } {
            known.insert(address, player);
        }
    }
    // The shared vehicles' copies: the ones this game simulates are named in its claims, the
    // others are withheld from harm.
    let mut simulated: BTreeMap<u64, EntityId> = BTreeMap::new();
    let mut copies = Vec::new();
    for (id, guid, simulating) in crate::vehicles::copies() {
        // SAFETY: the caller's promise.
        if let Some(address) = unsafe { hooks::entity_address(image, guid) } {
            if simulating {
                simulated.insert(address, id);
            } else {
                copies.push(address);
            }
        }
    }
    hooks::with_policy(|policy| {
        policy.set_stand_ins(known.keys().copied());
        policy.set_vehicle_copies(copies);
    });
    let local = image.read_u64(image.at(player::LOCAL_PLAYER)).unwrap_or(0);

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
                let Some(&player) = known.get(&damage.victim.address) else {
                    continue;
                };
                let Some(pose) = player::pose_of(image, damage.victim.address) else {
                    continue;
                };
                if struck.len() < PER_FRAME && !struck.iter().any(|s: &Struck| s.player == player) {
                    struck.push(Struck {
                        player,
                        weapon: damage.weapon,
                        point: pose.position,
                    });
                }
            }
            Event::Explosion { .. } | Event::Fire { .. } | Event::Projectile(_) => {
                blasts.push(event);
            }
            _ => {}
        }
    }
    // A launch that could not be measured leaves from the player along the camera.
    let fallback = reading.and_then(|me| {
        let (_, direction) = me.camera?;
        let [x, y, z] = me.position;
        Some(([x, y, z + 1.0], direction))
    });
    crate::blasts::observe(image, &blasts, local, me, fallback, &simulated);
    if let Ok(mut stand_ins) = STAND_INS.lock() {
        *stand_ins = known;
    }
    for report in reports(&shots, &struck, reading) {
        fight::report(report);
    }
}

/// The reports for one frame's shots and hits. Each hit goes with a shot of the same frame, in
/// order; a hit with no shot (a blow, or a shot the hook did not see) gets its own report, from
/// the player toward the stand-in.
pub(crate) fn reports(shots: &[Shot], struck: &[Struck], me: Option<&Reading>) -> Vec<Report> {
    let camera = me.and_then(|me| me.camera);
    let weapon = me.map_or(0, |me| me.weapon);
    let mut out = Vec::new();
    let mut hits = struck.iter();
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
        });
    }
    out
}

fn to_hit(struck: &Struck) -> Hit {
    Hit {
        target: struck.player.get(),
        point: struck.point,
        // The game's own reference to the body part is not a bone id the server knows.
        bone: 0,
    }
}

fn unit(from: [f32; 3], to: [f32; 3]) -> Option<[f32; 3]> {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    (length.is_finite() && length > 1e-3).then(|| [d[0] / length, d[1] / length, d[2] / length])
}

/// A server damage order for `target` is about to be carried out: let its damage through, even
/// when the game applies it a few frames later. `me` is this player's server id.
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
                    .find(|(_, player)| **player == target)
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
        }
    }

    fn struck(player: u64, at: [f32; 3]) -> Struck {
        Struck {
            player: PlayerId::new(player),
            weapon: 0xA271_9263,
            point: at,
        }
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
