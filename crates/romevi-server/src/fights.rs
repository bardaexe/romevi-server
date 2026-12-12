//! Health, wanted level and the police between the players' worlds
//! (protocol 9). The owner's decisions:
//!
//! - The server keeps every player's health. A game may report less health
//!   (its own world hurt the player), but more only as fast as
//!   [`REGEN_PER_SECOND`], or all of it after a death (the respawn). A game
//!   that claims more is sent the server's value back.
//! - Friendly fire: a player's hit on another player's stand-in takes
//!   [`FRIENDLY_SHARE`] of the damage, at most [`FRIENDLY_MOST`] a hit.
//! - One game runs the police where players are together: the one whose
//!   player is wanted most (`police_owner`). The other games keep none of
//!   their own there and show copies of that game's police; that game's
//!   police may hit their stand-ins ([`Hit::Local`]).
//! - A player who hits another player's police gets at least one wanted
//!   star; a wanted level that rises while others who fought recently stand
//!   near rises for them too (crimes done together). Each player keeps their
//!   own wanted level otherwise.

use std::time::{Duration, Instant};

use romevi_session::{Combat, MAX_WOUNDS, PlayerId, Transform, Wound, action};

/// The most one hit by the police of another player's world takes.
pub(crate) const LOCAL_MOST: u16 = 50;
/// The most one hit on another player's hostile takes there.
pub(crate) const HOSTILE_MOST: u16 = 200;
/// How far a hit may land from the one who reports it.
pub(crate) const HIT_REACH: f32 = 150.0;
/// The most hits one player's reports count in a second.
pub(crate) const HITS_PER_SECOND: u32 = 15;
/// How fast health may rise without a respawn.
pub(crate) const REGEN_PER_SECOND: f32 = 5.0;
/// Players this near commit crimes together.
pub(crate) const TOGETHER: f32 = 40.0;
/// How recently a player aimed, shot or hit to count as fighting.
pub(crate) const FOUGHT_RECENTLY: Duration = Duration::from_secs(10);
/// How long a wanted level the server raised waits for the game to take it
/// before the game's own report counts again.
pub(crate) const RAISE_WAIT: Duration = Duration::from_secs(10);

/// One player's health and wanted level as the server keeps them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Standing {
    health: Option<f32>,
    dead: bool,
    seen_at: Option<Instant>,
    pub(crate) wanted: u8,
    /// When the server raised `wanted` above the game's own level.
    raised_at: Option<Instant>,
    fought_at: Option<Instant>,
    hits_window: Option<Instant>,
    hits_counted: u32,
    /// Damage ordered on this player's hostiles, sent with its next state.
    pub(crate) wounds: Vec<Wound>,
}

impl Standing {
    /// Take a game's report of its own player. Returns whether the wanted
    /// level rose by the player's own doing.
    pub(crate) fn observe(
        &mut self,
        pose: Transform,
        police_elsewhere: bool,
        now: Instant,
    ) -> bool {
        let Some(combat) = pose.combat() else {
            return false;
        };
        let flags = pose.action().flags;
        if flags & (action::AIMING | action::SHOOTING) != 0 {
            self.fought_at = Some(now);
        }
        let dead = flags & action::DEAD != 0 || combat.health == 0;
        let reported = if dead { 0.0 } else { f32::from(combat.health) };
        let elapsed = self
            .seen_at
            .map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f32());
        self.health = Some(match self.health {
            None => reported,
            // The respawn: all of it.
            Some(_) if self.dead && !dead => reported,
            Some(kept) => reported.min(kept + REGEN_PER_SECOND * elapsed),
        });
        self.dead = dead;
        self.seen_at = Some(now);

        // While another game runs the police here, this game keeps none and
        // its own level means nothing.
        if police_elsewhere {
            return false;
        }
        let waiting = self
            .raised_at
            .is_some_and(|at| now.saturating_duration_since(at) < RAISE_WAIT);
        let rose = combat.wanted > self.wanted;
        if combat.wanted >= self.wanted || !waiting {
            self.wanted = combat.wanted;
            self.raised_at = None;
        }
        rose
    }

    /// The server's health and wanted level in place of the game's own.
    pub(crate) fn apply(&self, pose: Transform) -> Transform {
        let Some(combat) = pose.combat() else {
            return pose;
        };
        let health = self.health.map_or(combat.health, |health| {
            health.round().clamp(0.0, f32::from(u16::MAX)) as u16
        });
        pose.with_combat(Some(Combat {
            health,
            wanted: self.wanted,
            ..combat
        }))
        .unwrap_or(pose)
    }

    pub(crate) fn hurt(&mut self, damage: u16) {
        if let Some(health) = self.health.as_mut() {
            *health = (*health - f32::from(damage)).max(0.0);
        }
    }

    /// At least `level` stars, for the game to take.
    pub(crate) fn raise(&mut self, level: u8, now: Instant) {
        if self.wanted < level {
            self.wanted = level;
            self.raised_at = Some(now);
        }
    }

    pub(crate) fn clear_wanted(&mut self) {
        self.wanted = 0;
        self.raised_at = None;
    }

    pub(crate) fn fought(&mut self, now: Instant) {
        self.fought_at = Some(now);
    }

    pub(crate) fn fought_recently(&self, now: Instant) -> bool {
        self.fought_at
            .is_some_and(|at| now.saturating_duration_since(at) <= FOUGHT_RECENTLY)
    }

    /// Whether one more hit may count this second.
    pub(crate) fn may_hit(&mut self, now: Instant) -> bool {
        if self
            .hits_window
            .is_none_or(|start| now.saturating_duration_since(start) >= Duration::from_secs(1))
        {
            self.hits_window = Some(now);
            self.hits_counted = 0;
        }
        self.hits_counted += 1;
        self.hits_counted <= HITS_PER_SECOND
    }

    pub(crate) fn wound(&mut self, wound: Wound) {
        if self.wounds.len() == MAX_WOUNDS {
            self.wounds.remove(0);
        }
        self.wounds.push(wound);
    }
}

/// One member as `police_owner` weighs it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wanted {
    pub(crate) id: PlayerId,
    pub(crate) pose: Option<Transform>,
    pub(crate) wanted: u8,
}

/// Whose game runs the police around `viewer`, when it is not the viewer's
/// own: the most wanted member within the area the viewer sees
/// (`validate::INTEREST_RADIUS`), when wanted more than the viewer (on a
/// tie, the earlier seat).
pub(crate) fn police_owner(viewer: Wanted, members: &[Wanted]) -> Option<PlayerId> {
    let here = viewer.pose?;
    members
        .iter()
        .filter(|other| other.id != viewer.id && other.wanted > 0)
        .filter(|other| {
            other.wanted > viewer.wanted || (other.wanted == viewer.wanted && other.id < viewer.id)
        })
        .filter(|other| {
            other
                .pose
                .is_some_and(|pose| crate::validate::within_interest(here, pose))
        })
        .max_by(|a, b| a.wanted.cmp(&b.wanted).then(b.id.cmp(&a.id)))
        .map(|owner| owner.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::Action;

    fn pose(at: [f32; 3], health: u16, wanted: u8, flags: u16) -> Transform {
        Transform::new(at, 0.0)
            .unwrap()
            .with_action(Action {
                flags,
                ..Action::default()
            })
            .unwrap()
            .with_combat(Some(Combat {
                wanted,
                weapon: 0,
                health,
                aim: None,
            }))
            .unwrap()
    }

    #[test]
    fn health_rises_only_slowly_except_after_a_respawn() {
        let start = Instant::now();
        let mut standing = Standing::default();
        standing.observe(pose([0.0; 3], 200, 0, 0), false, start);
        standing.hurt(8);
        assert_eq!(
            standing
                .apply(pose([0.0; 3], 200, 0, 0))
                .combat()
                .unwrap()
                .health,
            192
        );
        // A game that claims all its health back gets 5 a second.
        standing.observe(
            pose([0.0; 3], 200, 0, 0),
            false,
            start + Duration::from_secs(1),
        );
        assert_eq!(
            standing
                .apply(pose([0.0; 3], 200, 0, 0))
                .combat()
                .unwrap()
                .health,
            197
        );
        // Its own world hurting it counts at once.
        standing.observe(
            pose([0.0; 3], 120, 0, 0),
            false,
            start + Duration::from_secs(2),
        );
        assert_eq!(
            standing
                .apply(pose([0.0; 3], 200, 0, 0))
                .combat()
                .unwrap()
                .health,
            120
        );
        // Dead, then respawned with all of it.
        standing.observe(
            pose([0.0; 3], 0, 0, action::DEAD),
            false,
            start + Duration::from_secs(3),
        );
        standing.observe(
            pose([0.0; 3], 200, 0, 0),
            false,
            start + Duration::from_secs(4),
        );
        assert_eq!(
            standing
                .apply(pose([0.0; 3], 200, 0, 0))
                .combat()
                .unwrap()
                .health,
            200
        );
    }

    #[test]
    fn a_raised_wanted_level_waits_for_the_game_then_its_report_counts() {
        let start = Instant::now();
        let mut standing = Standing::default();
        assert!(!standing.observe(pose([0.0; 3], 200, 0, 0), false, start));
        standing.raise(1, start);
        standing.observe(
            pose([0.0; 3], 200, 0, 0),
            false,
            start + Duration::from_secs(1),
        );
        assert_eq!(standing.wanted, 1);
        // The game took it and its police then raised it further.
        assert!(standing.observe(
            pose([0.0; 3], 200, 3, 0),
            false,
            start + Duration::from_secs(2)
        ));
        assert_eq!(standing.wanted, 3);
        // Lost the police.
        standing.observe(
            pose([0.0; 3], 200, 0, 0),
            false,
            start + Duration::from_secs(3),
        );
        assert_eq!(standing.wanted, 0);
        // A game that never takes a raise is believed again after the wait.
        standing.raise(2, start + Duration::from_secs(4));
        standing.observe(
            pose([0.0; 3], 200, 0, 0),
            false,
            start + Duration::from_secs(15),
        );
        assert_eq!(standing.wanted, 0);
        // While another game runs the police, the game's own report means nothing.
        standing.raise(1, start + Duration::from_secs(16));
        standing.observe(
            pose([0.0; 3], 200, 0, 0),
            true,
            start + Duration::from_secs(40),
        );
        assert_eq!(standing.wanted, 1);
    }

    #[test]
    fn the_most_wanted_near_player_runs_the_police() {
        let near = |id: u64, x: f32, wanted: u8| Wanted {
            id: PlayerId::new(id),
            pose: Some(pose([x, 0.0, 0.0], 200, wanted, 0)),
            wanted,
        };
        let members = [
            near(1, 0.0, 0),
            near(2, 10.0, 3),
            near(3, 20.0, 1),
            near(4, 500.0, 5),
        ];
        assert_eq!(police_owner(members[0], &members), Some(PlayerId::new(2)));
        assert_eq!(police_owner(members[2], &members), Some(PlayerId::new(2)));
        assert_eq!(police_owner(members[1], &members), None);
        // The far one runs its own; on a tie the earlier seat runs them.
        assert_eq!(police_owner(members[3], &members), None);
        let tied = [near(1, 0.0, 2), near(2, 5.0, 2)];
        assert_eq!(police_owner(tied[1], &tied), Some(PlayerId::new(1)));
        assert_eq!(police_owner(tied[0], &tied), None);
        // Nobody wanted: every game keeps its own.
        let calm = [near(1, 0.0, 0), near(2, 5.0, 0)];
        assert_eq!(police_owner(calm[1], &calm), None);
    }

    #[test]
    fn hits_are_counted_per_second() {
        let start = Instant::now();
        let mut standing = Standing::default();
        assert_eq!(
            (0..20).filter(|_| standing.may_hit(start)).count(),
            HITS_PER_SECOND as usize
        );
        assert!(standing.may_hit(start + Duration::from_secs(1)));
    }
}
