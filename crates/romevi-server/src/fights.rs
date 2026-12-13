//! Fights between players: the server is the referee (protocol 14, phase 1 of
//! `docs/design/SERVER-AUTHORITY.md`).
//!
//! - **Health.** The server keeps every player's health. A game may report less (its own world
//!   hurt the player: a fall, drowning), but more only as fast as [`REGEN_PER_SECOND`], or all of
//!   it after a respawn. Others are shown the server's value, not the game's own.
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
//! - **Coming back** is `SpawnPlayer` only ([`Standing::respawn`]).
//!
//! The server keeps no wanted level: police are off in every game, and what stars mean is the
//! resources' business.

pub(crate) mod weapons;

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use romevi_session::packet::Hit;
use romevi_session::{Combat, PlayerId, Transform, action};

/// How fast health may rise without a respawn, in the game's units a second.
pub(crate) const REGEN_PER_SECOND: f32 = 5.0;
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
const KILL_CREDIT: Duration = Duration::from_secs(10);
/// The maximum health assumed until a game reports its own.
const DEFAULT_MAX_HEALTH: f32 = 200.0;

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
}

/// One player's health and fight as the server keeps them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Standing {
    health: Option<f32>,
    max_health: Option<f32>,
    dead: bool,
    /// The server declared the death: the game's reports of life wait for a respawn.
    declared: bool,
    seen_at: Option<Instant>,
    pub(crate) history: History,
    last_hurt: Option<(PlayerId, u32, Instant)>,
    /// Shots in the current second: when it started, and how many.
    shots: Option<(Instant, u32)>,
}

impl Standing {
    /// Take a game's report of its own player (`at`, the server's clock). A death the server
    /// did not declare (the game's own world killed the player) is returned once.
    pub(crate) fn observe(&mut self, pose: Transform, now: Instant, at: u32) -> Option<Death> {
        self.history.push(at, pose.position());
        let combat = pose.combat()?;
        if combat.max_health > 0 {
            self.max_health = Some(f32::from(combat.max_health));
        }
        let dead = pose.action().flags & action::DEAD != 0 || combat.health == 0;
        let elapsed = self
            .seen_at
            .map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f32());
        self.seen_at = Some(now);
        if self.declared {
            return None;
        }
        let reported = if dead { 0.0 } else { f32::from(combat.health) };
        self.health = Some(match self.health {
            None => reported,
            Some(kept) => reported.min(kept + REGEN_PER_SECOND * elapsed),
        });
        if dead && !self.dead {
            self.dead = true;
            let credited = self
                .last_hurt
                .filter(|(_, _, when)| now.saturating_duration_since(*when) <= KILL_CREDIT);
            return Some(Death {
                killer: credited.map(|(killer, _, _)| killer),
                weapon: credited.map_or(0, |(_, weapon, _)| weapon),
            });
        }
        None
    }

    /// The server's health in place of the game's own.
    pub(crate) fn apply(&self, pose: Transform) -> Transform {
        let Some(combat) = pose.combat() else {
            return pose;
        };
        let health = self.health.map_or(combat.health, |health| {
            health.round().clamp(0.0, f32::from(u16::MAX)) as u16
        });
        let mut action = pose.action();
        if self.declared {
            action.flags |= action::DEAD;
        }
        pose.with_combat(Some(Combat { health, ..combat }))
            .and_then(|pose| pose.with_action(action))
            .unwrap_or(pose)
    }

    pub(crate) fn dead(&self) -> bool {
        self.dead
    }

    /// The health the server keeps, in the game's units, and the maximum.
    pub(crate) fn health(&self) -> (f32, f32) {
        let max = self.max_health.unwrap_or(DEFAULT_MAX_HEALTH);
        (self.health.unwrap_or(max), max)
    }

    /// Take `amount` (the game's units) dealt by `attacker` with `weapon`: the health left,
    /// and whether this killed.
    pub(crate) fn hurt(
        &mut self,
        amount: f32,
        attacker: PlayerId,
        weapon: u32,
        now: Instant,
    ) -> (f32, bool) {
        self.harm(amount, Some(attacker), weapon, now)
    }

    /// Take `amount` as [`Standing::hurt`] does, blamed on `attacker` or, with none, on nobody
    /// (an explosion or fire of the world's): a death that follows is then nobody's kill.
    pub(crate) fn harm(
        &mut self,
        amount: f32,
        attacker: Option<PlayerId>,
        weapon: u32,
        now: Instant,
    ) -> (f32, bool) {
        let (health, _) = self.health();
        let left = (health - amount).max(0.0);
        self.health = Some(left);
        self.last_hurt = attacker.map(|attacker| (attacker, weapon, now));
        let killed = left <= 0.0 && !self.dead;
        if killed {
            self.dead = true;
            self.declared = true;
        }
        (left, killed)
    }

    /// A shot from this player: false past [`MAX_SHOTS_PER_SECOND`].
    pub(crate) fn shoot(&mut self, now: Instant) -> bool {
        match &mut self.shots {
            Some((since, count))
                if now.saturating_duration_since(*since) < Duration::from_secs(1) =>
            {
                *count += 1;
                *count <= MAX_SHOTS_PER_SECOND
            }
            shots => {
                *shots = Some((now, 1));
                true
            }
        }
    }

    /// Spawned again: alive with all their health, and nothing kept from before.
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

/// What resources set for fights.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rules {
    /// Damage of a weapon in points of a 100-point bar, in place of the table's.
    pub damage: BTreeMap<u32, f32>,
    /// Whether players on the same team hurt each other.
    pub friendly_fire: bool,
    pub teams: BTreeMap<PlayerId, String>,
    pub zones: BTreeMap<String, Zone>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            damage: BTreeMap::new(),
            friendly_fire: true,
            teams: BTreeMap::new(),
            zones: BTreeMap::new(),
        }
    }
}

/// A rule change from a resource (`romevi_script::FightRule`).
impl Rules {
    pub(crate) fn change(&mut self, rule: romevi_script::FightRule) {
        use romevi_script::FightRule;
        match rule {
            FightRule::WeaponDamage { weapon, damage } => match damage {
                Some(damage) if damage.is_finite() => {
                    self.damage.insert(weapon, damage.clamp(0.0, 1000.0));
                }
                _ => {
                    self.damage.remove(&weapon);
                }
            },
            FightRule::FriendlyFire { enabled } => self.friendly_fire = enabled,
            FightRule::Team { player, team } => match team {
                Some(team) => {
                    self.teams.insert(PlayerId::new(player), team);
                }
                None => {
                    self.teams.remove(&PlayerId::new(player));
                }
            },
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
                    self.zones.insert(name, Zone { center, radius });
                }
                _ => {
                    self.zones.remove(&name);
                }
            },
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
}

/// One side of a hit, as the referee sees it.
pub(crate) struct Fighter<'a> {
    pub id: PlayerId,
    pub standing: &'a Standing,
    /// Where the player is now; none when not in the world.
    pub position: Option<[f32; 3]>,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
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
    if shooter.standing.dead() {
        return Err(Refusal::Shooter);
    }
    if target.id == shooter.id {
        return Err(Refusal::Target);
    }
    let now_at = target.position.ok_or(Refusal::Target)?;
    if target.standing.dead() {
        return Err(Refusal::Dead);
    }
    let when = rewound(shot.seen, now, window);
    let then = target.standing.history.at(when).unwrap_or(now_at);
    let point = shot.hit.point;
    if !point.iter().all(|c| c.is_finite()) || distance(point, then) > HIT_TOLERANCE {
        return Err(Refusal::Missed);
    }
    if weapons::class(shot.weapon).close() {
        let attacker = shooter.standing.history.at(when).unwrap_or(from);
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
    if !rules.friendly_fire && rules.teammates(shooter.id, target.id) {
        return Err(Refusal::FriendlyFire);
    }
    Ok(rules.damage(shot.weapon))
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::Action;

    fn pose(health: u16, flags: u16) -> Transform {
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
                max_health: 200,
                aim: None,
            }))
            .unwrap()
    }

    fn health(standing: &Standing) -> u16 {
        standing.apply(pose(200, 0)).combat().unwrap().health
    }

    #[test]
    fn health_rises_only_slowly_except_after_a_respawn() {
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let mut standing = Standing::default();
        // Its own world hurt it: 192 left.
        standing.observe(pose(192, 0), start, 0);
        assert_eq!(health(&standing), 192);
        // A game that claims all its health back gets 5 a second.
        standing.observe(pose(200, 0), start + second, 1000);
        assert_eq!(health(&standing), 197);
        // Its own world hurting it counts at once.
        standing.observe(pose(120, 0), start + second * 2, 2000);
        assert_eq!(health(&standing), 120);
        // Its own world killed it: a death, nobody's kill, told once.
        let died = standing.observe(pose(0, action::DEAD), start + second * 3, 3000);
        assert_eq!(
            died,
            Some(Death {
                killer: None,
                weapon: 0
            })
        );
        assert_eq!(
            standing.observe(pose(0, action::DEAD), start + second * 3, 3050),
            None
        );
        // Respawned: all of it.
        standing.respawn();
        standing.observe(pose(200, 0), start + second * 4, 4000);
        assert_eq!(health(&standing), 200);
    }

    #[test]
    fn a_death_the_server_declared_holds_until_the_respawn() {
        let now = Instant::now();
        let mut standing = Standing::default();
        standing.observe(pose(200, 0), now, 0);
        let attacker = PlayerId::new(9);
        assert_eq!(standing.hurt(150.0, attacker, 7, now), (50.0, false));
        assert_eq!(standing.hurt(150.0, attacker, 7, now), (0.0, true));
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
        let shooter = Fighter {
            id: PlayerId::new(1),
            standing: &shooter_standing,
            position: Some([0.0; 3]),
        };
        let target = Fighter {
            id: PlayerId::new(2),
            standing: &target_standing,
            position: Some([30.0, 0.0, 0.0]),
        };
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
        let me = Fighter {
            id: PlayerId::new(1),
            standing: &target_standing,
            position: Some([30.0, 0.0, 0.0]),
        };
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
        let shooter = Fighter {
            id: PlayerId::new(1),
            standing: &near,
            position: Some([0.0; 3]),
        };
        let target = Fighter {
            id: PlayerId::new(2),
            standing: &far,
            position: Some([5.0, 0.0, 0.0]),
        };
        let hit = shot(0, [5.0, 0.0, 1.0]);
        let mut rules = Rules::default();
        rules.change(FightRule::WeaponDamage {
            weapon: PISTOL,
            damage: Some(40.0),
        });
        assert_eq!(judge(&hit, 0, 200, &shooter, &target, &rules), Ok(40.0));
        rules.change(FightRule::WeaponDamage {
            weapon: PISTOL,
            damage: None,
        });
        assert_eq!(judge(&hit, 0, 200, &shooter, &target, &rules), Ok(25.0));
        // Teammates hurt each other until friendly fire is off.
        for player in [1, 2] {
            rules.change(FightRule::Team {
                player,
                team: Some("blue".into()),
            });
        }
        assert_eq!(judge(&hit, 0, 200, &shooter, &target, &rules), Ok(25.0));
        rules.change(FightRule::FriendlyFire { enabled: false });
        assert_eq!(
            judge(&hit, 0, 200, &shooter, &target, &rules),
            Err(Refusal::FriendlyFire)
        );
        rules.change(FightRule::Team {
            player: 2,
            team: Some("red".into()),
        });
        assert_eq!(judge(&hit, 0, 200, &shooter, &target, &rules), Ok(25.0));
        // No one is hurt in a safe zone, nor from one.
        rules.change(FightRule::SafeZone {
            name: "spawn".into(),
            center: [5.0, 1.0, 100.0],
            radius: Some(2.0),
        });
        assert_eq!(
            judge(&hit, 0, 200, &shooter, &target, &rules),
            Err(Refusal::SafeZone)
        );
        rules.change(FightRule::SafeZone {
            name: "spawn".into(),
            center: [0.0; 3],
            radius: None,
        });
        assert_eq!(judge(&hit, 0, 200, &shooter, &target, &rules), Ok(25.0));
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
