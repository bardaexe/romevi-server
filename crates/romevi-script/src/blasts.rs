//! Explosions, projectiles and fire, for server resources (phase 3 of
//! `docs/design/SERVER-AUTHORITY.md`). The server decides every explosion, launch and fire a game
//! claims, and computes the damage to players from distance; resources set the rules it decides
//! by, and can make explosions and fires of their own.
//!
//! | Function | |
//! | --- | --- |
//! | `SetExplosionAllowed(type, allowed)` | An explosion type (a number, or `'all'`) allowed or not |
//! | `SetExplosionDamage(type, damage, radius)` | Damage at the centre in points of a 100-point bar, and the radius in metres it falls to nothing at; `nil` damage: the server's table again |
//! | `SetProjectileAllowed(weapon, allowed)` | A launcher or thrown weapon (a key, a `WEAPONSPEC_` name, or `'all'`) allowed or not |
//! | `SetFireAllowed(allowed)` | Fires players' games start |
//! | `AddNoBlastZone(name, x, y, z, radius)`, `RemoveNoBlastZone(name)` | No explosion, launch or fire is taken inside |
//! | `AddExplosion(x, y, z, type[, scale[, owner]])` | An explosion of the server's, shown in every game in range, its damage computed as any other's; `owner` is the player blamed |
//! | `StartFire(x, y, z[, owner])` | A fire in the world |
//! | `SetPlayerOnFire(player[, owner])` | Set a player alight |
//!
//! What a game claims and the server takes is told as `romevi:explosion`, `romevi:projectile`
//! and `romevi:fire`, with the claimer as `source`; the damage as `romevi:playerDamaged` (with
//! `cause`) and `romevi:playerDied`.

use std::sync::{Arc, Mutex};

use mlua::Value;

use crate::runtime::{Outbound, Resource, State};

/// What a resource sets or does for explosions, projectiles and fire; the server applies it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "blast", rename_all = "snake_case")]
pub enum Blast {
    /// An explosion type allowed or not; no type: every type (and each type's own setting is
    /// forgotten).
    ExplosionAllowed {
        kind: Option<u32>,
        allowed: bool,
    },
    /// An explosion type's damage at the centre (points of a 100-point bar) and the radius it
    /// reaches; no damage: the table's again.
    ExplosionDamage {
        kind: u32,
        damage: Option<f32>,
        radius: Option<f32>,
    },
    /// A projectile's weapon allowed or not; no weapon: every weapon.
    ProjectileAllowed {
        weapon: Option<u32>,
        allowed: bool,
    },
    FireAllowed {
        allowed: bool,
    },
    /// A zone where no explosion, launch or fire is taken: a circle on the ground, any height;
    /// no radius removes it.
    Zone {
        name: String,
        center: [f32; 3],
        radius: Option<f32>,
    },
    /// The server's own explosion.
    Explode {
        at: [f32; 3],
        kind: u32,
        scale: f32,
        owner: Option<u64>,
    },
    /// The server's own fire: in the world, or on `player`.
    Ignite {
        at: [f32; 3],
        owner: Option<u64>,
        player: Option<u64>,
    },
}

/// The farthest a place may be from the map's centre.
const MAP: f32 = 30_000.0;
/// The highest explosion type a resource names.
const MAX_KIND: i64 = 1023;

/// A resource's state and its name: who set a rule.
type Sender = (Arc<Mutex<State>>, String);

fn send((state, resource): &Sender, blast: Blast) -> mlua::Result<()> {
    let mut state = state
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))?;
    if state.outgoing.len() >= 256 {
        return Err(mlua::Error::runtime("outgoing limit"));
    }
    state.outgoing.push_back(Outbound::Blast {
        resource: resource.clone(),
        blast,
    });
    Ok(())
}

fn place(x: f32, y: f32, z: f32) -> Option<[f32; 3]> {
    let at = [x, y, z];
    at.iter()
        .all(|v| v.is_finite() && v.abs() <= MAP)
        .then_some(at)
}

/// An explosion type, or `'all'` (none).
fn kind(value: &Value, usage: &str) -> mlua::Result<Option<u32>> {
    match value {
        Value::String(text) if text.to_str()?.eq_ignore_ascii_case("all") => Ok(None),
        Value::Integer(kind) if (0..=MAX_KIND).contains(kind) => Ok(Some(*kind as u32)),
        Value::Number(kind) if kind.fract() == 0.0 && (0.0..=MAX_KIND as f64).contains(kind) => {
            Ok(Some(*kind as u32))
        }
        _ => Err(mlua::Error::runtime(usage.to_owned())),
    }
}

/// A weapon key, a `WEAPONSPEC_` name, or `'all'` (none).
fn weapon(value: &Value, usage: &str) -> mlua::Result<Option<u32>> {
    match value {
        Value::String(text) => {
            let text = text.to_str()?;
            if text.eq_ignore_ascii_case("all") {
                Ok(None)
            } else {
                Ok(Some(romevi_session::natives::joaat(&text)))
            }
        }
        Value::Integer(key) => Ok(Some(*key as u32)),
        Value::Number(key) if key.fract() == 0.0 => Ok(Some(*key as i64 as u32)),
        _ => Err(mlua::Error::runtime(usage.to_owned())),
    }
}

fn player(id: Option<i64>, usage: &str) -> mlua::Result<Option<u64>> {
    match id {
        None => Ok(None),
        Some(id) if id > 0 => Ok(Some(id as u64)),
        Some(_) => Err(mlua::Error::runtime(usage.to_owned())),
    }
}

/// The functions of the table above, in a server resource.
pub(crate) fn install(resource: &Resource, name: &str) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let globals = lua.globals();

    let state: Sender = (Arc::clone(&resource.state), name.to_owned());
    globals.set(
        "SetExplosionAllowed",
        lua.create_function(move |_, (kind, allowed): (Value, bool)| {
            let kind = self::kind(
                &kind,
                "SetExplosionAllowed(type, allowed): an explosion type from 0 to 1023, or 'all'",
            )?;
            send(&state, Blast::ExplosionAllowed { kind, allowed })
        })?,
    )?;

    let state: Sender = (Arc::clone(&resource.state), name.to_owned());
    globals.set(
        "SetExplosionDamage",
        lua.create_function(
            move |_, (kind, damage, radius): (Value, Option<f32>, Option<f32>)| {
                const USAGE: &str = "SetExplosionDamage(type, damage, radius): an explosion type, damage from 0 to 1000 points or nil, a radius from 0.5 to 100 metres or nil";
                let kind = self::kind(&kind, USAGE)?.ok_or_else(|| mlua::Error::runtime(USAGE))?;
                if damage.is_some_and(|d| !d.is_finite() || !(0.0..=1000.0).contains(&d))
                    || radius.is_some_and(|r| !r.is_finite() || !(0.5..=100.0).contains(&r))
                {
                    return Err(mlua::Error::runtime(USAGE));
                }
                send(
                    &state,
                    Blast::ExplosionDamage {
                        kind,
                        damage,
                        radius,
                    },
                )
            },
        )?,
    )?;

    let state: Sender = (Arc::clone(&resource.state), name.to_owned());
    globals.set(
        "SetProjectileAllowed",
        lua.create_function(move |_, (weapon, allowed): (Value, bool)| {
            let weapon = self::weapon(
                &weapon,
                "SetProjectileAllowed(weapon, allowed): a weapon key or WEAPONSPEC_ name, or 'all'",
            )?;
            send(&state, Blast::ProjectileAllowed { weapon, allowed })
        })?,
    )?;

    let state: Sender = (Arc::clone(&resource.state), name.to_owned());
    globals.set(
        "SetFireAllowed",
        lua.create_function(move |_, allowed: bool| send(&state, Blast::FireAllowed { allowed }))?,
    )?;

    let state: Sender = (Arc::clone(&resource.state), name.to_owned());
    globals.set(
        "AddNoBlastZone",
        lua.create_function(
            move |_, (name, x, y, z, radius): (String, f32, f32, f32, f32)| {
                let center = place(x, y, z);
                if name.is_empty()
                    || name.len() > 64
                    || center.is_none()
                    || !radius.is_finite()
                    || radius <= 0.0
                    || radius > 10_000.0
                {
                    return Err(mlua::Error::runtime(
                        "AddNoBlastZone(name, x, y, z, radius): a name, a place on the map and a radius in metres",
                    ));
                }
                send(
                    &state,
                    Blast::Zone {
                        name,
                        center: center.unwrap_or_default(),
                        radius: Some(radius),
                    },
                )
            },
        )?,
    )?;

    let state: Sender = (Arc::clone(&resource.state), name.to_owned());
    globals.set(
        "RemoveNoBlastZone",
        lua.create_function(move |_, name: String| {
            send(
                &state,
                Blast::Zone {
                    name,
                    center: [0.0; 3],
                    radius: None,
                },
            )
        })?,
    )?;

    let state: Sender = (Arc::clone(&resource.state), name.to_owned());
    globals.set(
        "AddExplosion",
        lua.create_function(
            move |_,
                  (x, y, z, kind, scale, owner): (
                f32,
                f32,
                f32,
                Value,
                Option<f32>,
                Option<i64>,
            )| {
                const USAGE: &str = "AddExplosion(x, y, z, type[, scale[, owner]]): a place on the map, an explosion type, a scale from 0 to 4, the player blamed";
                let at = place(x, y, z).ok_or_else(|| mlua::Error::runtime(USAGE))?;
                let kind = self::kind(&kind, USAGE)?.ok_or_else(|| mlua::Error::runtime(USAGE))?;
                let scale = scale.unwrap_or(1.0);
                if !scale.is_finite() || !(0.0..=4.0).contains(&scale) {
                    return Err(mlua::Error::runtime(USAGE));
                }
                let owner = player(owner, USAGE)?;
                send(
                    &state,
                    Blast::Explode {
                        at,
                        kind,
                        scale,
                        owner,
                    },
                )
            },
        )?,
    )?;

    let state: Sender = (Arc::clone(&resource.state), name.to_owned());
    globals.set(
        "StartFire",
        lua.create_function(move |_, (x, y, z, owner): (f32, f32, f32, Option<i64>)| {
            const USAGE: &str =
                "StartFire(x, y, z[, owner]): a place on the map, the player blamed";
            let at = place(x, y, z).ok_or_else(|| mlua::Error::runtime(USAGE))?;
            let owner = player(owner, USAGE)?;
            send(
                &state,
                Blast::Ignite {
                    at,
                    owner,
                    player: None,
                },
            )
        })?,
    )?;

    let state: Sender = (Arc::clone(&resource.state), name.to_owned());
    globals.set(
        "SetPlayerOnFire",
        lua.create_function(move |_, (target, owner): (i64, Option<i64>)| {
            const USAGE: &str =
                "SetPlayerOnFire(player[, owner]): the player set alight, the player blamed";
            let target = player(Some(target), USAGE)?;
            let owner = player(owner, USAGE)?;
            send(
                &state,
                Blast::Ignite {
                    at: [0.0; 3],
                    owner,
                    player: target,
                },
            )
        })?,
    )?;
    Ok(())
}
