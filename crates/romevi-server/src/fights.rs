// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fights between players: the server is the referee (protocol 14, phase 1 of
//! `docs/design/SERVER-AUTHORITY.md`).
//!
//! - **Health.** The server keeps every player's health ([`Standing`]). A game may report its
//!   player with less (its own world hurt them: a fall, drowning), but with more only as fast as
//!   [`REGEN_PER_SECOND`] allows, or all of it after a respawn. Others are shown the server's
//!   value. A resource sets it with `SetPlayerHealth` ([`Standing::set`]), and the games are
//!   ordered to show it like damage.
//! - **Hits.** The shooter's game reports each shot (`fight.shot`) with what it hit. The server
//!   judges the hit against where the target was when the shooter saw it ([`History`]), looking
//!   back at most the hit-rewind window (`hit_rewind_ms`, [`DEFAULT_REWIND_MS`]): a shooter on a
//!   slow connection is not punished for it within that limit. The checks are basic sanity, not
//!   anti-cheat: the hit point is near the target then, the ray passes near the point, the shot
//!   leaves near the shooter, a blow lands within reach, and a game does not shoot faster than
//!   any weapon can (`ERROR rate` past [`MAX_SHOTS_PER_SECOND`]).
//! - **Damage** comes from the server's weapon table ([`weapons`]), then the resources' rules
//!   ([`Rules`]: weapon damage, friendly fire between teams, safe zones). The server lowers the
//!   health it keeps and orders every game concerned to show it; at zero the player is dead.
//! - **Coming back** is `player:Spawn` only ([`Standing::respawn`]).
//!
//! The server keeps no wanted level: police are off in every game, and what stars mean is the
//! resources' business.
pub(crate) mod weapons;

use romevi_session::packet::Hit;
use romevi_session::{Combat, PlayerId, Transform, action};
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};
/// After a resource sets a player's health, how long their game has to take it up: until then
/// its reports of life (sent before it had the order) do not change it.
pub(crate) const SET_GRACE: Duration = Duration::from_secs(2);
/// The hit-rewind window when `hit_rewind_ms` is not set, and the most it may be.
pub(crate) const DEFAULT_REWIND_MS: u32 = 200;
pub(crate) const MAX_REWIND_MS: u32 = 1000;
/// How far back positions are kept.
const HISTORY_MS: u32 = 2000;
const HISTORY_LEN: usize = 64;
/// A hit point this near the target's place at the time counts (a body's reach from its root,
/// with room for the game's own interpolation).
pub(crate) const HIT_TOLERANCE: f32 = 2.5;
/// A shot leaves this near its shooter (the camera can be well behind the character).
pub(crate) const ORIGIN_SLACK: f32 = 10.0;
/// The ray passes this near the point it hit.
pub(crate) const RAY_SLACK: f32 = 1.5;
/// No weapon reaches farther.
pub(crate) const MAX_RANGE: f32 = 1500.0;
/// A blow lands within this of its attacker.
pub(crate) const MELEE_REACH: f32 = 3.5;
/// Shots a second no weapon exceeds.
pub(crate) const MAX_SHOTS_PER_SECOND: u32 = 30;
/// A death within this long of a hit is that attacker's kill.
pub(crate) const KILL_CREDIT: Duration = Duration::from_secs(10);
/// The maximum health assumed until a game reports its own.
const DEFAULT_MAX_HEALTH: f32 = 200.0;
/// The most health may rise per second of server time without a respawn, in the game's units.
pub(crate) const REGEN_PER_SECOND: f32 = 5.0;
/// Where a player was, by the server's clock (milliseconds).
#[derive(Clone, Debug, Default)]
pub(crate) struct History(VecDeque<(u32, [f32; 3])>);

impl History {
    pub(crate) fn push(&mut self, at: u32, position: [f32; 3]) {
        if self.0.len() == HISTORY_LEN {
            self.0.pop_front();
        }
        while self
            .0
            .front()
            .is_some_and(|(then, _)| at.wrapping_sub(*then) > HISTORY_MS)
        {
            self.0.pop_front();
        }
        self.0.push_back((at, position));
    }

    /// Where the player was at `at`: between the two samples around it, the oldest before
    /// them all and the newest after.
    pub(crate) fn at(&self, at: u32) -> Option<[f32; 3]> {
        let ago = |then: u32| i64::from(at.wrapping_sub(then) as i32);
        let mut before = None;
        for &(then, position) in &self.0 {
            if ago(then) >= 0 {
                before = Some((then, position));
                continue;
            }
            let Some((start, from)) = before else {
                return Some(position);
            };
            let span = then.wrapping_sub(start).max(1) as f32;
            let t = at.wrapping_sub(start) as f32 / span;
            return Some(std::array::from_fn(|i| {
                from[i] + (position[i] - from[i]) * t
            }));
        }
        before.map(|(_, position)| position)
    }
}

/// A death the server declared or a game reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Death {
    pub killer: Option<PlayerId>,
    pub weapon: u32,
    /// The bone the killing blow hit (the game's tag); 0 when none or unknown.
    pub bone: u32,
}

/// One player's health and fight state as the server keeps it. Health is in the game's units
/// (its `Combat::health`, against its own maximum).
#[derive(Clone, Debug, Default)]
pub(crate) struct Standing {
    /// The health the server holds; none until the first report (or after a respawn).
    health: Option<f32>,
    /// The maximum the game last reported.
    max_health: Option<f32>,
    /// Dead, by the server's word or the game's, until a respawn.
    dead: bool,
    /// The server declared the death: the game's reports no longer count.
    declared: bool,
    /// When the last report carrying a combat state came.
    reported: Option<Instant>,
    /// Where the player was, by the server's clock.
    pub(crate) history: History,
    /// Who last hurt the player, with what, and when.
    attacker: Option<(PlayerId, u32, Instant)>,
    /// The current one-second window of shots: when it started and how many it has.
    shots: Option<(Instant, u32)>,
    /// When a resource last set the health.
    set_at: Option<Instant>,
}

impl Standing {
    /// Take the player's own game's report of its character, at `now` (server clock `at` in
    /// milliseconds). Returns the death the game reports, once.
    pub(crate) fn observe(&mut self, pose: Transform, now: Instant, at: u32) -> Option<Death> {
        self.history.push(at, pose.position());
        let combat = pose.combat()?;
        if combat.max_health > 0 {
            self.max_health = Some(f32::from(combat.max_health));
        }
        let dead = pose.action().has(action::DEAD) || combat.health == 0;
        let elapsed = self.reported.map_or(0.0, |then| {
            now.saturating_duration_since(then).as_secs_f32()
        });
        self.reported = Some(now);
        if self.declared {
            return None;
        }
        let reported = if dead { 0.0 } else { f32::from(combat.health) };
        // A resource's set is held until the game has had time to take it up.
        let held = self
            .set_at
            .is_some_and(|set| now.saturating_duration_since(set) < SET_GRACE);
        self.health = Some(match self.health {
            None => reported,
            Some(kept) if !dead && held => kept,
            Some(kept) => reported.min(kept + REGEN_PER_SECOND * elapsed),
        });
        if !dead || self.dead {
            return None;
        }
        self.dead = true;
        let credit = self
            .attacker
            .filter(|(_, _, when)| now.saturating_duration_since(*when) <= KILL_CREDIT);
        Some(Death {
            killer: credit.map(|(killer, _, _)| killer),
            weapon: credit.map_or(0, |(_, weapon, _)| weapon),
            bone: 0,
        })
    }

    /// What others are shown of this player: `pose` with the server's health.
    pub(crate) fn apply(&self, pose: Transform) -> Transform {
        let Some(combat) = pose.combat() else {
            return pose;
        };
        let health = self.health.map_or(combat.health, |kept| {
            kept.round().clamp(0.0, f32::from(u16::MAX)) as u16
        });
        let shown = pose.with_combat(Some(Combat { health, ..combat }));
        let shown = if self.declared {
            shown.and_then(|shown| {
                let mut motion = shown.action();
                motion.flags |= action::DEAD;
                shown.with_action(motion)
            })
        } else {
            shown
        };
        shown.unwrap_or(pose)
    }

    pub(crate) fn dead(&self) -> bool {
        self.dead
    }

    /// `(health, maximum)`, the maximum assumed when no game reported one and the health full
    /// when none is kept.
    pub(crate) fn health(&self) -> (f32, f32) {
        let max = self.max_health.unwrap_or(DEFAULT_MAX_HEALTH);
        (self.health.unwrap_or(max), max)
    }

    /// The server deals `amount` with `weapon`, blamed on `attacker` (none: the world's own
    /// explosion or fire). Returns the health left and whether this killed.
    pub(crate) fn harm(
        &mut self,
        amount: f32,
        attacker: Option<PlayerId>,
        weapon: u32,
        now: Instant,
    ) -> (f32, bool) {
        let left = (self.health().0 - amount).max(0.0);
        self.health = Some(left);
        // With no one to blame, a death that follows is nobody's kill.
        self.attacker = attacker.map(|who| (who, weapon, now));
        let killed = left <= 0.0 && !self.dead;
        if killed {
            self.dead = true;
            self.declared = true;
        }
        (left, killed)
    }

    /// A resource sets the health, at once and past the regeneration limit. Refused for a dead
    /// player or a value that is not a number.
    pub(crate) fn set(&mut self, health: f32, now: Instant) -> Option<(f32, bool)> {
        if self.dead || !health.is_finite() {
            return None;
        }
        let health = health.clamp(0.0, self.health().1);
        self.health = Some(health);
        self.set_at = Some(now);
        let killed = health <= 0.0;
        if killed {
            self.dead = true;
            self.declared = true;
            self.attacker = None;
        }
        Some((health, killed))
    }

    /// Count a shot; false past [`MAX_SHOTS_PER_SECOND`] in the current one-second window.
    pub(crate) fn shoot(&mut self, now: Instant) -> bool {
        match &mut self.shots {
            Some((start, count))
                if now.saturating_duration_since(*start) < Duration::from_secs(1) =>
            {
                *count = count.saturating_add(1);
                *count <= MAX_SHOTS_PER_SECOND
            }
            _ => {
                self.shots = Some((now, 1));
                true
            }
        }
    }

    /// Spawned again: everything starts over but the maximum health.
    pub(crate) fn respawn(&mut self) {
        *self = Self {
            max_health: self.max_health,
            ..Self::default()
        };
    }
}

/// A safe zone: no one inside it is hurt by a player, and no one inside it hurts a player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Zone {
    pub center: [f32; 3],
    /// Metres, measured on the ground (height does not count).
    pub radius: f32,
}

/// Who set each of a set of rules (by `K`, what the rule is about): a resource's rules go when
/// it stops. A rule set back to the default has no owner; a rule another resource changes is
/// that one's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Owners<K>(BTreeMap<K, String>);

impl<K> Default for Owners<K> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<K: Ord + Clone> Owners<K> {
    /// `owner` set the rule about `key`, or (`set` false) put it back to the default.
    pub(crate) fn mark(&mut self, key: K, owner: &str, set: bool) {
        if set {
            self.0.insert(key, owner.to_owned());
        } else {
            self.0.remove(&key);
        }
    }

    /// Forget the owners of the rules `keep` refuses.
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        self.0.retain(|key, _| keep(key));
    }

    /// The rules `owner` set, forgotten.
    pub(crate) fn take(&mut self, owner: &str) -> Vec<K> {
        let keys: Vec<K> = self
            .0
            .iter()
            .filter(|(_, by)| *by == owner)
            .map(|(key, _)| key.clone())
            .collect();
        for key in &keys {
            self.0.remove(key);
        }
        keys
    }
}

/// What a fight rule is about, for its owner.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Owned {
    Damage(u32),
    FriendlyFire,
    Team(PlayerId),
    Zone(String),
}

/// What resources set for fights.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rules {
    /// Damage of a weapon in points of a 100-point bar, in place of the table's.
    pub damage: BTreeMap<u32, f32>,
    /// Whether players on the same team hurt each other.
    pub friendly_fire: bool,
    pub teams: BTreeMap<PlayerId, String>,
    pub zones: BTreeMap<String, Zone>,
    /// The resource that set each.
    owners: Owners<Owned>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            damage: BTreeMap::new(),
            friendly_fire: true,
            teams: BTreeMap::new(),
            zones: BTreeMap::new(),
            owners: Owners::default(),
        }
    }
}

/// A rule change from a resource (`romevi_script::FightRule`).
impl Rules {
    /// Take `owner`'s rule.
    pub(crate) fn change(&mut self, owner: &str, rule: romevi_script::FightRule) {
        use romevi_script::FightRule;
        match rule {
            FightRule::WeaponDamage { weapon, damage } => match damage {
                Some(damage) if damage.is_finite() => {
                    self.damage.insert(weapon, damage.clamp(0.0, 1000.0));
                    self.owners.mark(Owned::Damage(weapon), owner, true);
                }
                _ => {
                    self.damage.remove(&weapon);
                    self.owners.mark(Owned::Damage(weapon), owner, false);
                }
            },
            FightRule::FriendlyFire { enabled } => {
                self.friendly_fire = enabled;
                self.owners.mark(Owned::FriendlyFire, owner, !enabled);
            }
            FightRule::Team { player, team } => {
                let player = PlayerId::new(player);
                self.owners.mark(Owned::Team(player), owner, team.is_some());
                match team {
                    Some(team) => {
                        self.teams.insert(player, team);
                    }
                    None => {
                        self.teams.remove(&player);
                    }
                }
            }
            FightRule::SafeZone {
                name,
                center,
                radius,
            } => match radius {
                Some(radius)
                    if radius.is_finite()
                        && radius > 0.0
                        && center.iter().all(|c| c.is_finite()) =>
                {
                    self.owners.mark(Owned::Zone(name.clone()), owner, true);
                    self.zones.insert(name, Zone { center, radius });
                }
                _ => {
                    self.owners.mark(Owned::Zone(name.clone()), owner, false);
                    self.zones.remove(&name);
                }
            },
        }
    }

    /// Resource `owner` stopped: the rules it set go back to the defaults.
    pub(crate) fn stopped(&mut self, owner: &str) {
        for key in self.owners.take(owner) {
            match key {
                Owned::Damage(weapon) => {
                    self.damage.remove(&weapon);
                }
                Owned::FriendlyFire => self.friendly_fire = true,
                Owned::Team(player) => {
                    self.teams.remove(&player);
                }
                Owned::Zone(name) => {
                    self.zones.remove(&name);
                }
            }
        }
    }

    /// The points a hit with `weapon` takes.
    pub(crate) fn damage(&self, weapon: u32) -> f32 {
        self.damage
            .get(&weapon)
            .copied()
            .unwrap_or_else(|| weapons::class(weapon).damage())
    }

    pub(crate) fn safe(&self, at: [f32; 3]) -> bool {
        self.zones
            .values()
            .any(|zone| (at[0] - zone.center[0]).hypot(at[1] - zone.center[1]) <= zone.radius)
    }

    pub(crate) fn teammates(&self, a: PlayerId, b: PlayerId) -> bool {
        self.teams
            .get(&a)
            .is_some_and(|team| self.teams.get(&b) == Some(team))
    }
}

/// Why a hit was not taken. The code goes to the shooter's game (`romevi:refused`) and its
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
    /// The shooter or the target is in a safe zone.
    SafeZone = 8,
    /// Teammates, with friendly fire off.
    FriendlyFire = 9,
    /// A resource made the target invincible (a shared ped, `SetEntityInvincible`).
    Invincible = 10,
}

/// One side of a hit, as the referee sees it: a player, or a shared ped (by its entity id).
pub(crate) struct Fighter<'a> {
    pub id: u64,
    pub dead: bool,
    pub history: &'a History,
    /// Where it is now; none when not in the world.
    pub position: Option<[f32; 3]>,
}

impl<'a> Fighter<'a> {
    /// A player as their standing has them.
    pub(crate) fn player(id: PlayerId, standing: &'a Standing, position: Option<[f32; 3]>) -> Self {
        Self {
            id: id.get(),
            dead: standing.dead(),
            history: &standing.history,
            position,
        }
    }
}

/// The straight-line distance between two points, in metres.
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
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
        if distance(shot.origin, from) > ORIGIN_SLACK {
            return Err(Refusal::Origin);
        }
        let length = shot.direction.iter().map(|c| c * c).sum::<f32>().sqrt();
        if !length.is_finite() || length < 0.5 {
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
    if rules.safe(from) || rules.safe(then) || rules.safe(now_at) {
        return Err(Refusal::SafeZone);
    }
    if !rules.friendly_fire && rules.teammates(PlayerId::new(shooter.id), PlayerId::new(target.id))
    {
        return Err(Refusal::FriendlyFire);
    }
    Ok(rules.damage(shot.weapon))
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::Action;

    /// A pose at the origin with these action flags and a combat state of `health` out of
    /// `max_health`.
    fn reporting(health: u16, max_health: u16, flags: u16) -> Transform {
        Transform::new([0.0; 3], 0.0)
            .unwrap()
            .with_action(Action {
                flags,
                ..Action::default()
            })
            .unwrap()
            .with_combat(Some(Combat {
                weapon: 0,
                health,
                max_health,
                aim: None,
            }))
            .unwrap()
    }

    fn pose(health: u16, flags: u16) -> Transform {
        reporting(health, 200, flags)
    }

    /// The health others are shown of this player.
    fn shown(standing: &Standing) -> u16 {
        standing.apply(pose(1, 0)).combat().unwrap().health
    }

    fn later(start: Instant, seconds: f32) -> Instant {
        start + Duration::from_secs_f32(seconds)
    }

    #[test]
    fn health_rises_only_slowly_except_after_a_respawn() {
        let start = Instant::now();
        let mut standing = Standing::default();
        assert_eq!(standing.observe(pose(150, 0), start, 0), None);
        assert_eq!(shown(&standing), 150);
        // The game claims full health a second later: it rises by 5.
        assert_eq!(
            standing.observe(pose(200, 0), later(start, 1.0), 1000),
            None
        );
        assert_eq!(shown(&standing), 155);
        // Less counts at once.
        assert_eq!(standing.observe(pose(90, 0), later(start, 3.0), 3000), None);
        assert_eq!(shown(&standing), 90);
        assert_eq!(
            standing.observe(pose(90, action::DEAD), later(start, 4.0), 4000),
            Some(Death {
                killer: None,
                weapon: 0,
                bone: 0
            })
        );
        assert!(standing.dead());
        assert_eq!(shown(&standing), 0);
        assert_eq!(
            standing.observe(pose(0, action::DEAD), later(start, 5.0), 5000),
            None
        );
        standing.respawn();
        assert!(!standing.dead());
        assert_eq!(
            standing.observe(pose(200, 0), later(start, 6.0), 6000),
            None
        );
        assert_eq!(shown(&standing), 200);
    }

    #[test]
    fn a_death_the_game_reports_credits_a_recent_attacker() {
        let start = Instant::now();
        let attacker = PlayerId::new(4);
        let weapon = 0x1B06_D571;
        for (after, credited) in [(9.5, true), (10.0, true), (11.0, false)] {
            let mut standing = Standing::default();
            standing.observe(pose(200, 0), start, 0);
            assert_eq!(
                standing.harm(30.0, Some(attacker), weapon, start),
                (170.0, false)
            );
            let death = standing.observe(pose(170, action::DEAD), later(start, after), 100);
            let expected = if credited {
                Death {
                    killer: Some(attacker),
                    weapon,
                    bone: 0,
                }
            } else {
                Death {
                    killer: None,
                    weapon: 0,
                    bone: 0,
                }
            };
            assert_eq!(death, Some(expected), "{after} s after the hit");
        }
        // A blow of the world's own clears the last attacker.
        let mut standing = Standing::default();
        standing.harm(30.0, Some(attacker), weapon, start);
        standing.harm(30.0, None, 0, start);
        assert_eq!(
            standing.observe(pose(0, 0), later(start, 1.0), 0),
            Some(Death {
                killer: None,
                weapon: 0,
                bone: 0
            })
        );
    }

    #[test]
    fn a_set_health_is_held_through_the_grace_time() {
        let start = Instant::now();
        let mut standing = Standing::default();
        standing.observe(pose(200, 0), start, 0);
        assert_eq!(standing.set(80.0, start), Some((80.0, false)));
        // The game had not taken it up yet.
        standing.observe(pose(200, 0), later(start, 1.5), 1500);
        assert_eq!(standing.health(), (80.0, 200.0));
        // After the grace, it rises from 80 at the regeneration rate.
        standing.observe(pose(200, 0), later(start, 3.5), 3500);
        assert_eq!(standing.health(), (90.0, 200.0));
        assert_eq!(standing.set(f32::NAN, start), None);
        assert_eq!(
            standing.set(1000.0, later(start, 4.0)),
            Some((200.0, false))
        );
        // A dead report counts even within the grace time.
        let mut dying = standing.clone();
        assert!(
            dying
                .observe(pose(150, action::DEAD), later(start, 4.5), 4500)
                .is_some()
        );
        assert_eq!(dying.health().0, 0.0);
        assert_eq!(dying.set(100.0, later(start, 5.0)), None);
        // Setting 0 kills, as nobody's kill, and the server's death holds.
        assert_eq!(standing.set(0.0, later(start, 5.0)), Some((0.0, true)));
        assert!(standing.dead());
        assert_eq!(
            standing.observe(pose(0, action::DEAD), later(start, 5.5), 5500),
            None
        );
        assert_eq!(standing.set(50.0, later(start, 6.0)), None);
    }

    #[test]
    fn health_defaults_to_full_of_the_reported_maximum() {
        let start = Instant::now();
        let mut standing = Standing::default();
        assert_eq!(standing.health(), (200.0, 200.0));
        standing.observe(reporting(250, 300, 0), start, 0);
        assert_eq!(standing.health(), (250.0, 300.0));
        standing.respawn();
        assert_eq!(standing.health(), (300.0, 300.0));
    }

    #[test]
    fn others_are_shown_the_server_s_health() {
        let start = Instant::now();
        let mut standing = Standing::default();
        let on_foot = Transform::new([1.0, 2.0, 3.0], 0.5).unwrap();
        assert_eq!(standing.apply(on_foot), on_foot);
        // None kept yet: the game's own value.
        assert_eq!(standing.apply(pose(123, 0)), pose(123, 0));
        standing.observe(pose(200, 0), start, 0);
        assert_eq!(standing.set(99.5, start), Some((99.5, false)));
        let shown = standing.apply(pose(200, action::AIMING));
        assert_eq!(shown.combat().unwrap().health, 100);
        assert_eq!(shown.action(), pose(200, action::AIMING).action());
    }

    #[test]
    fn a_death_the_server_declared_holds_until_the_respawn() {
        let now = Instant::now();
        let mut standing = Standing::default();
        standing.observe(pose(200, 0), now, 0);
        let attacker = PlayerId::new(9);
        assert_eq!(standing.harm(150.0, Some(attacker), 7, now), (50.0, false));
        assert_eq!(standing.harm(150.0, Some(attacker), 7, now), (0.0, true));
        // Its game still says it lives: the server's word holds, and others are shown it dead.
        assert_eq!(standing.observe(pose(200, 0), now, 50), None);
        let shown = standing.apply(pose(200, 0));
        assert!(shown.action().has(action::DEAD));
        assert_eq!(shown.combat().unwrap().health, 0);
        standing.respawn();
        assert!(!standing.dead());
    }

    #[test]
    fn history_gives_where_a_player_was_between_samples() {
        let mut history = History::default();
        history.push(1000, [0.0; 3]);
        history.push(1100, [10.0, 0.0, 0.0]);
        assert_eq!(history.at(1050), Some([5.0, 0.0, 0.0]));
        assert_eq!(history.at(900), Some([0.0; 3]));
        assert_eq!(history.at(1200), Some([10.0, 0.0, 0.0]));
        // Old samples go.
        history.push(4000, [1.0; 3]);
        assert_eq!(history.at(1000), Some([1.0; 3]));
    }

    #[test]
    fn the_window_bounds_how_far_back_a_hit_is_judged() {
        assert_eq!(rewound(900, 1000, 200), 900);
        assert_eq!(rewound(500, 1000, 200), 800);
        // A time ahead of the server is taken as now.
        assert_eq!(rewound(1100, 1000, 200), 1000);
        // Across the clock's wrap.
        assert_eq!(rewound(u32::MAX - 49, 50, 200), u32::MAX - 49);
    }

    fn standing_at(points: &[(u32, [f32; 3])]) -> Standing {
        let mut standing = Standing::default();
        for (at, position) in points {
            standing.history.push(*at, *position);
        }
        standing
    }

    const PISTOL: u32 = 0x6370_1876;

    fn shot(seen: u32, point: [f32; 3]) -> Shot {
        Shot {
            seen,
            weapon: PISTOL,
            origin: [0.0, 0.0, 1.0],
            direction: [1.0, 0.0, 0.0],
            hit: Hit {
                target: 2,
                point,
                bone: 0,
            },
        }
    }

    #[test]
    fn hits_are_judged_where_the_target_was_when_the_shooter_saw_it() {
        let shooter_standing = standing_at(&[(0, [0.0; 3])]);
        // The target ran from x 10 to x 30 between 600 and 1000.
        let target_standing = standing_at(&[
            (600, [10.0, 0.0, 0.0]),
            (800, [20.0, 0.0, 0.0]),
            (1000, [30.0, 0.0, 0.0]),
        ]);
        let shooter = Fighter::player(PlayerId::new(1), &shooter_standing, Some([0.0; 3]));
        let target = Fighter::player(PlayerId::new(2), &target_standing, Some([30.0, 0.0, 0.0]));
        let rules = Rules::default();
        // Seen 200 ms ago, where it was then: taken, with the pistol's damage.
        assert_eq!(
            judge(
                &shot(800, [20.0, 0.0, 1.0]),
                1000,
                200,
                &shooter,
                &target,
                &rules
            ),
            Ok(25.0)
        );
        // Seen 400 ms ago: judged 200 ms back at most, where it no longer was.
        assert_eq!(
            judge(
                &shot(600, [10.0, 0.0, 1.0]),
                1000,
                200,
                &shooter,
                &target,
                &rules
            ),
            Err(Refusal::Missed)
        );
        // A wider window takes it.
        assert_eq!(
            judge(
                &shot(600, [10.0, 0.0, 1.0]),
                1000,
                400,
                &shooter,
                &target,
                &rules
            ),
            Ok(25.0)
        );
        // A ray that does not pass the point.
        let mut sideways = shot(1000, [30.0, 0.0, 1.0]);
        sideways.direction = [0.0, 1.0, 0.0];
        assert_eq!(
            judge(&sideways, 1000, 200, &shooter, &target, &rules),
            Err(Refusal::Ray)
        );
        // A shot that leaves far from the shooter.
        let mut elsewhere = shot(1000, [30.0, 0.0, 1.0]);
        elsewhere.origin = [0.0, 50.0, 0.0];
        assert_eq!(
            judge(&elsewhere, 1000, 200, &shooter, &target, &rules),
            Err(Refusal::Origin)
        );
        // A blow from 30 m.
        let mut punch = shot(1000, [30.0, 0.0, 1.0]);
        punch.weapon = 0;
        assert_eq!(
            judge(&punch, 1000, 200, &shooter, &target, &rules),
            Err(Refusal::Reach)
        );
        // Oneself.
        let me = Fighter::player(PlayerId::new(1), &target_standing, Some([30.0, 0.0, 0.0]));
        assert_eq!(
            judge(
                &shot(1000, [30.0, 0.0, 1.0]),
                1000,
                200,
                &shooter,
                &me,
                &rules
            ),
            Err(Refusal::Target)
        );
    }

    #[test]
    fn resources_set_damage_teams_and_safe_zones() {
        use romevi_script::FightRule;
        let near = standing_at(&[(0, [0.0; 3])]);
        let far = standing_at(&[(0, [5.0, 0.0, 0.0])]);
        let shooter = Fighter::player(PlayerId::new(1), &near, Some([0.0; 3]));
        let target = Fighter::player(PlayerId::new(2), &far, Some([5.0, 0.0, 0.0]));
        let hit = shot(0, [5.0, 0.0, 1.0]);
        let mut rules = Rules::default();
        rules.change(
            "test",
            FightRule::WeaponDamage {
                weapon: PISTOL,
                damage: Some(40.0),
            },
        );
        assert_eq!(judge(&hit, 0, 200, &shooter, &target, &rules), Ok(40.0));
        rules.change(
            "test",
            FightRule::WeaponDamage {
                weapon: PISTOL,
                damage: None,
            },
        );
        assert_eq!(judge(&hit, 0, 200, &shooter, &target, &rules), Ok(25.0));
        // Teammates hurt each other until friendly fire is off.
        for player in [1, 2] {
            rules.change(
                "test",
                FightRule::Team {
                    player,
                    team: Some("blue".into()),
                },
            );
        }
        assert_eq!(judge(&hit, 0, 200, &shooter, &target, &rules), Ok(25.0));
        rules.change("test", FightRule::FriendlyFire { enabled: false });
        assert_eq!(
            judge(&hit, 0, 200, &shooter, &target, &rules),
            Err(Refusal::FriendlyFire)
        );
        rules.change(
            "test",
            FightRule::Team {
                player: 2,
                team: Some("red".into()),
            },
        );
        assert_eq!(judge(&hit, 0, 200, &shooter, &target, &rules), Ok(25.0));
        // No one is hurt in a safe zone, nor from one.
        rules.change(
            "test",
            FightRule::SafeZone {
                name: "spawn".into(),
                center: [5.0, 1.0, 100.0],
                radius: Some(2.0),
            },
        );
        assert_eq!(
            judge(&hit, 0, 200, &shooter, &target, &rules),
            Err(Refusal::SafeZone)
        );
        rules.change(
            "test",
            FightRule::SafeZone {
                name: "spawn".into(),
                center: [0.0; 3],
                radius: None,
            },
        );
        assert_eq!(judge(&hit, 0, 200, &shooter, &target, &rules), Ok(25.0));
    }

    #[test]
    fn a_resource_s_fight_rules_go_when_it_stops() {
        use romevi_script::FightRule;
        let zone = |name: &str, radius| FightRule::SafeZone {
            name: name.into(),
            center: [0.0; 3],
            radius,
        };
        let mut rules = Rules::default();
        rules.change(
            "arena",
            FightRule::WeaponDamage {
                weapon: PISTOL,
                damage: Some(40.0),
            },
        );
        rules.change("arena", FightRule::FriendlyFire { enabled: false });
        rules.change(
            "arena",
            FightRule::Team {
                player: 1,
                team: Some("blue".into()),
            },
        );
        rules.change("arena", zone("spawn", Some(10.0)));
        rules.change("arena", zone("gone", Some(10.0)));
        rules.change("arena", zone("gone", None));
        rules.change("lobby", zone("lobby", Some(10.0)));
        // The other resource's team for player 1 is now its own.
        rules.change(
            "lobby",
            FightRule::Team {
                player: 1,
                team: Some("red".into()),
            },
        );
        rules.stopped("arena");
        assert_eq!(rules.damage(PISTOL), 25.0);
        assert!(rules.friendly_fire);
        assert_eq!(
            rules.teams.get(&PlayerId::new(1)).map(String::as_str),
            Some("red")
        );
        assert_eq!(rules.zones.keys().collect::<Vec<_>>(), ["lobby"]);
        rules.stopped("lobby");
        assert_eq!(rules, Rules::default());
    }

    #[test]
    fn no_game_shoots_faster_than_any_weapon() {
        let now = Instant::now();
        let mut standing = Standing::default();
        assert!((0..MAX_SHOTS_PER_SECOND).all(|_| standing.shoot(now)));
        assert!(!standing.shoot(now));
        assert!(standing.shoot(now + Duration::from_secs(1)));
    }
}
