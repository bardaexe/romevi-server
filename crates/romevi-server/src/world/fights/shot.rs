// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shot judged: where the target was when the shooter saw it, and whether the hit counts.
use super::{
    HIT_TOLERANCE, History, MAX_RANGE, MELEE_REACH, ORIGIN_SLACK, RAY_SLACK, Rules, Standing,
    weapons,
};
use romevi_session::PlayerId;
use romevi_session::packet::Hit;

/// A shot's direction shorter than this is no direction.
const MIN_DIRECTION: f32 = 0.5;

/// Why a hit was not taken. The code goes to the shooter's game (the order `refused`) and its
/// telemetry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The shooter is not in the world, or dead.
    Shooter = 1,
    /// No such target in the world, or the shooter itself.
    Target = 2,
    /// The target is dead already.
    Dead = 3,
    /// The hit point was not near the target when the shooter saw it.
    Missed = 4,
    /// The shot did not leave near the shooter.
    Origin = 5,
    /// The ray does not pass near the point.
    Ray = 6,
    /// A blow from out of reach.
    Reach = 7,
    // 8 was a safe zone, since removed; the number stays unused so the others keep theirs.
    /// Teammates, with friendly fire off.
    FriendlyFire = 9,
    /// A resource made the target invincible (a shared ped's `SetInvincible`, or a player's).
    Invincible = 10,
    /// Farther than the shooter's defined weapon reaches (`Weapon.Define`'s `range`).
    Range = 11,
    /// The target was not in the shooter's game's view, now or lately: an honest game cannot
    /// hit a stand-in it does not have (`crate::world::sight`).
    Unseen = 12,
    /// No ray reaches the target from round the shot's origin: cover stands between.
    Cover = 13,
    /// It does not pass the server's own checks, or a resource does not allow the weapon.
    Weapon = 14,
    /// Faster than a resource lets the weapon fire.
    Pace = 15,
    /// The server has no round for it (`crate::world::ammo`).
    Rounds = 16,
}

impl Refusal {
    /// The code the shooter's game is told: one for all the server's own checks, which are the
    /// server's to know.
    pub(crate) const fn told(self) -> u32 {
        match self {
            Self::Weapon | Self::Pace | Self::Rounds => Self::Weapon as u32,
            other => other as u32,
        }
    }
}

/// One side of a hit, as the referee sees it: a player, or a shared ped (by its entity id).
pub(crate) struct Fighter<'a> {
    pub id: u64,
    pub dead: bool,
    pub history: &'a History,
    /// Where it is now; none when not in the world.
    pub position: Option<[f32; 3]>,
    /// A player (whose weapon may be one a resource defined), not a shared ped.
    pub player: bool,
    /// How far from it a shot of its may leave, in metres.
    pub slack: f32,
}

impl<'a> Fighter<'a> {
    /// A player as their standing has them.
    pub(crate) fn player(id: PlayerId, standing: &'a Standing, position: Option<[f32; 3]>) -> Self {
        Self {
            id: id.get(),
            dead: standing.dead(),
            history: &standing.history,
            position,
            player: true,
            slack: ORIGIN_SLACK,
        }
    }
}

/// The straight-line distance between two points, in metres.
pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// How far `origin` is from the shooter at server time `now` or anywhere they were within the
/// rewind `window`: the shot was on its way that long.
pub(crate) fn strayed(
    origin: [f32; 3],
    history: &History,
    from: [f32; 3],
    (now, window): (u32, u32),
) -> f32 {
    history
        .since(now.wrapping_sub(window))
        .map(|place| distance(origin, place))
        .fold(distance(origin, from), f32::min)
}

/// The time a hit is judged at: what the shooter saw, but no older than the window and no
/// later than now.
pub(crate) fn rewound(seen: u32, now: u32, window: u32) -> u32 {
    let ago = now.wrapping_sub(seen) as i32;
    if ago < 0 {
        now
    } else if ago as u32 > window {
        now.wrapping_sub(window)
    } else {
        seen
    }
}

/// What a shot is: its weapon, its ray and its hit.
pub(crate) struct Shot {
    pub seen: u32,
    pub weapon: u32,
    pub origin: [f32; 3],
    pub direction: [f32; 3],
    pub hit: Hit,
}

/// A shot as a game claims it (`fight.shot`): a [`Shot`] once it hit something, and whose.
pub(crate) struct Claim {
    pub seen: u32,
    pub weapon: u32,
    pub origin: [f32; 3],
    pub direction: [f32; 3],
    pub hit: Option<Hit>,
    /// The shared ped that fired, by its entity id; none for the game's own player.
    pub shooter: Option<u32>,
    /// The pull of the trigger it belongs to (0: not said).
    pub pull: u8,
}

/// Judge a hit at server time `now` with the rewind `window`: the points of damage it takes,
/// or why it is refused.
pub(crate) fn judge(
    shot: &Shot,
    now: u32,
    window: u32,
    shooter: &Fighter,
    target: &Fighter,
    rules: &Rules,
) -> Result<f32, Refusal> {
    let from = shooter.position.ok_or(Refusal::Shooter)?;
    if shooter.dead {
        return Err(Refusal::Shooter);
    }
    if target.id == shooter.id {
        return Err(Refusal::Target);
    }
    let now_at = target.position.ok_or(Refusal::Target)?;
    if target.dead {
        return Err(Refusal::Dead);
    }
    let when = rewound(shot.seen, now, window);
    let then = target.history.at(when).unwrap_or(now_at);
    let point = shot.hit.point;
    if !point.iter().all(|c| c.is_finite()) || distance(point, then) > HIT_TOLERANCE {
        return Err(Refusal::Missed);
    }
    if weapons::class(shot.weapon).close() {
        let attacker = shooter.history.at(when).unwrap_or(from);
        if distance(attacker, then).min(distance(from, then)) > MELEE_REACH {
            return Err(Refusal::Reach);
        }
    } else {
        if strayed(shot.origin, shooter.history, from, (now, window)) > shooter.slack {
            return Err(Refusal::Origin);
        }
        let length = shot.direction.iter().map(|c| c * c).sum::<f32>().sqrt();
        if !length.is_finite() || length < MIN_DIRECTION {
            return Err(Refusal::Ray);
        }
        let unit = shot.direction.map(|c| c / length);
        let to: [f32; 3] = std::array::from_fn(|i| point[i] - shot.origin[i]);
        let along: f32 = (0..3).map(|i| to[i] * unit[i]).sum();
        let off = (distance(point, shot.origin).powi(2) - along * along)
            .max(0.0)
            .sqrt();
        if along < -RAY_SLACK || along > MAX_RANGE || off > RAY_SLACK {
            return Err(Refusal::Ray);
        }
    }
    within_limits(shot, from, rules)?;
    if !rules.friendly_fire && rules.teammates(PlayerId::new(shooter.id), PlayerId::new(target.id))
    {
        return Err(Refusal::FriendlyFire);
    }
    let variant = shooter
        .player
        .then(|| rules.variant(PlayerId::new(shooter.id), shot.weapon))
        .flatten();
    let Some(variant) = variant else {
        return Ok(rules.damage(shot.weapon));
    };
    defined_damage(shot, from, variant, rules.damage(shot.weapon))
}

/// Whether resources let the shot's weapon hurt, and that far from the shooter at `from`.
fn within_limits(shot: &Shot, from: [f32; 3], rules: &Rules) -> Result<(), Refusal> {
    if !rules.limits.allowed(shot.weapon) {
        return Err(Refusal::Weapon);
    }
    let range = rules.limits.range(shot.weapon);
    if range.is_some_and(|range| distance(from, shot.hit.point) > range) {
        return Err(Refusal::Range);
    }
    Ok(())
}

/// A hit with a weapon a resource defined: refused beyond its range; its damage (the base
/// weapon's, `base`, when it sets none), times its headshot multiplier on the head.
fn defined_damage(
    shot: &Shot,
    from: [f32; 3],
    variant: &romevi_script::WeaponVariant,
    base: f32,
) -> Result<f32, Refusal> {
    if variant
        .range
        .is_some_and(|range| distance(from, shot.hit.point) > range)
    {
        return Err(Refusal::Range);
    }
    let damage = variant.damage.unwrap_or(base);
    let head =
        romevi_session::bones::part(shot.hit.bone) == Some(romevi_session::bones::Part::Head);
    Ok(if head {
        damage * variant.headshot
    } else {
        damage
    })
}
