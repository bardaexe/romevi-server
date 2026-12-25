// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::standing::{Dealt, split};
use super::*;
use romevi_session::Action;
use romevi_session::packet::Hit;
use romevi_session::{Combat, PlayerId, Transform, action};
use std::time::{Duration, Instant};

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
    assert_eq!(standing.observe(pose(150, 0), (start, 0), false), None);
    assert_eq!(shown(&standing), 150);
    // The game claims full health a second later: it rises by 5.
    assert_eq!(
        standing.observe(pose(200, 0), (later(start, 1.0), 1000), false),
        None
    );
    assert_eq!(shown(&standing), 155);
    // Less counts at once.
    assert_eq!(
        standing.observe(pose(90, 0), (later(start, 3.0), 3000), false),
        None
    );
    assert_eq!(shown(&standing), 90);
    assert_eq!(
        standing.observe(pose(90, action::DEAD), (later(start, 4.0), 4000), false),
        Some(Death {
            killer: None,
            weapon: 0,
            bone: 0
        })
    );
    assert!(standing.dead());
    assert_eq!(shown(&standing), 0);
    assert_eq!(
        standing.observe(pose(0, action::DEAD), (later(start, 5.0), 5000), false),
        None
    );
    standing.respawn();
    assert!(!standing.dead());
    assert_eq!(
        standing.observe(pose(200, 0), (later(start, 6.0), 6000), false),
        None
    );
    assert_eq!(shown(&standing), 200);
}

#[test]
fn a_game_that_still_shows_the_old_death_after_a_spawn_reports_no_new_one() {
    let start = Instant::now();
    let died = |death: Option<Death>| death.is_some();
    let mut standing = Standing::default();
    standing.observe(pose(130, 0), (start, 0), false);
    standing.set(0.0, start);
    standing.respawn();
    // On its way before the spawn, and while their player stands up.
    let old = standing.observe(pose(0, action::DEAD), (later(start, 0.1), 100), false);
    assert!(!died(old) && !standing.dead());
    standing.observe(pose(130, 0), (later(start, 0.3), 300), false);
    assert_eq!(shown(&standing), 130);
    // Seen alive once: the next death is one, however soon.
    let new = standing.observe(pose(0, action::DEAD), (later(start, 0.4), 400), false);
    assert!(died(new) && standing.dead());

    // Never shown alive: a dead player after a while, so that they come back again.
    standing.respawn();
    let first = standing.observe(pose(0, action::DEAD), (later(start, 10.0), 10_000), false);
    let soon = standing.observe(pose(0, action::DEAD), (later(start, 12.0), 12_000), false);
    assert!(!died(first) && !died(soon));
    let late = standing.observe(pose(0, action::DEAD), (later(start, 13.0), 13_000), false);
    assert!(died(late));
}

#[test]
fn a_death_the_game_reports_credits_a_recent_attacker() {
    let start = Instant::now();
    let attacker = PlayerId::new(4);
    let weapon = 0x1B06_D571;
    for (after, credited) in [(9.5, true), (10.0, true), (11.0, false)] {
        let mut standing = Standing::default();
        standing.observe(pose(200, 0), (start, 0), false);
        let dealt = standing.harm(30.0, Some(attacker), weapon, start);
        assert_eq!((dealt.health, dealt.killed), (170.0, false));
        let death = standing.observe(pose(170, action::DEAD), (later(start, after), 100), false);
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
        standing.observe(pose(0, 0), (later(start, 1.0), 0), false),
        Some(Death {
            killer: None,
            weapon: 0,
            bone: 0
        })
    );
}

#[test]
fn a_hit_that_took_nothing_does_not_take_the_kill() {
    let start = Instant::now();
    let (attacker, bystander) = (PlayerId::new(4), PlayerId::new(5));
    let weapon = 0x1B06_D571;
    let mut standing = Standing::default();
    standing.observe(pose(200, 0), (start, 0), false);
    standing.harm(30.0, Some(attacker), weapon, start);
    let nothing = standing.harm(0.0, Some(bystander), 7, later(start, 1.0));
    assert_eq!(nothing.health, 170.0);
    // Nor does a blow of the world's own that took nothing clear the attacker.
    standing.harm(0.0, None, 0, later(start, 1.5));
    assert_eq!(
        standing.observe(pose(0, 0), (later(start, 2.0), 0), false),
        Some(Death {
            killer: Some(attacker),
            weapon,
            bone: 0
        })
    );
}

#[test]
fn a_set_health_is_held_through_the_grace_time() {
    let start = Instant::now();
    let mut standing = Standing::default();
    standing.observe(pose(200, 0), (start, 0), false);
    assert_eq!(standing.set(80.0, start), Some((80.0, false)));
    // The game had not taken it up yet.
    standing.observe(pose(200, 0), (later(start, 1.5), 1500), false);
    assert_eq!(standing.health(), (80.0, 200.0));
    // After the grace, it rises from 80 at the regeneration rate.
    standing.observe(pose(200, 0), (later(start, 3.5), 3500), false);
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
            .observe(pose(150, action::DEAD), (later(start, 4.5), 4500), false)
            .is_some()
    );
    assert_eq!(dying.health().0, 0.0);
    assert_eq!(dying.set(100.0, later(start, 5.0)), None);
    // Setting 0 kills, as nobody's kill, and the server's death holds.
    assert_eq!(standing.set(0.0, later(start, 5.0)), Some((0.0, true)));
    assert!(standing.dead());
    assert_eq!(
        standing.observe(pose(0, action::DEAD), (later(start, 5.5), 5500), false),
        None
    );
    assert_eq!(standing.set(50.0, later(start, 6.0)), None);
}

#[test]
fn health_defaults_to_full_of_the_reported_maximum() {
    let start = Instant::now();
    let mut standing = Standing::default();
    assert_eq!(standing.health(), (200.0, 200.0));
    standing.observe(reporting(250, 300, 0), (start, 0), false);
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
    standing.observe(pose(200, 0), (start, 0), false);
    assert_eq!(standing.set(99.5, start), Some((99.5, false)));
    let shown = standing.apply(pose(200, action::AIMING));
    assert_eq!(shown.combat().unwrap().health, 100);
    assert_eq!(shown.action(), pose(200, action::AIMING).action());
}

#[test]
fn a_death_the_server_declared_holds_until_the_respawn() {
    let now = Instant::now();
    let mut standing = Standing::default();
    standing.observe(pose(200, 0), (now, 0), false);
    let attacker = PlayerId::new(9);
    let dealt = standing.harm(150.0, Some(attacker), 7, now);
    assert_eq!((dealt.health, dealt.killed), (50.0, false));
    let dealt = standing.harm(150.0, Some(attacker), 7, now);
    assert_eq!((dealt.health, dealt.killed), (0.0, true));
    // Its game still says it lives: the server's word holds, and others are shown it dead.
    assert_eq!(standing.observe(pose(200, 0), (now, 50), false), None);
    let shown = standing.apply(pose(200, 0));
    assert!(shown.action().has(action::DEAD));
    assert_eq!(shown.combat().unwrap().health, 0);
    let bare = Transform::new([1.0, 2.0, 3.0], 0.5).unwrap();
    assert!(
        standing.apply(bare).action().has(action::DEAD),
        "a report that says nothing of a fight too"
    );
    standing.respawn();
    assert!(!standing.dead());
}

#[test]
fn the_armour_takes_a_blow_until_it_is_empty_and_the_rest_comes_off_the_health() {
    assert_eq!(split(30.0, 50.0), (30.0, 0.0));
    assert_eq!(split(80.0, 50.0), (50.0, 30.0));
    assert_eq!(split(25.0, 0.0), (0.0, 25.0));
    let now = Instant::now();
    let mut standing = Standing::default();
    standing.observe(pose(200, 0), (now, 0), false);
    assert_eq!(standing.set_armour(50.0), Some(50.0));
    // A preview deals nothing.
    let foreseen = standing.preview(30.0);
    assert_eq!(standing.armour(), 50.0);
    // All of it on the armour: the health stays.
    let dealt = standing.harm(30.0, Some(PlayerId::new(4)), 7, now);
    assert_eq!(dealt, foreseen);
    assert_eq!(
        dealt,
        Dealt {
            health: 200.0,
            armour: 20.0,
            from_armour: 30.0,
            killed: false
        }
    );
    // The armour empties, and the rest comes off the health.
    let dealt = standing.harm(50.0, Some(PlayerId::new(4)), 7, now);
    assert_eq!(
        (dealt.health, dealt.armour, dealt.from_armour),
        (170.0, 0.0, 20.0)
    );
    assert_eq!(standing.health().0, 170.0);
    // Death comes at 0 health only.
    standing.set_armour(100.0);
    let dealt = standing.harm(250.0, None, 0, now);
    assert_eq!(
        (dealt.health, dealt.armour, dealt.killed),
        (20.0, 0.0, false)
    );
    let dealt = standing.harm(20.0, None, 0, now);
    assert!(dealt.killed);
}

#[test]
fn the_armour_is_the_server_s_and_a_death_takes_it() {
    let now = Instant::now();
    let mut standing = Standing::default();
    assert_eq!(standing.armour(), 0.0);
    // At most the most a player has, and a number.
    assert_eq!(standing.set_armour(250.0), Some(MAX_ARMOUR));
    assert_eq!(standing.set_armour(-5.0), Some(0.0));
    assert_eq!(standing.set_armour(f32::NAN), None);
    // A spawn of the living keeps it.
    standing.set_armour(60.0);
    standing.respawn();
    assert_eq!(standing.armour(), 60.0);
    // A death the game reports takes it; the dead are not given any.
    standing.observe(pose(200, 0), (now, 0), false);
    assert!(
        standing
            .observe(pose(0, action::DEAD), (now, 10), false)
            .is_some()
    );
    assert_eq!(standing.armour(), 0.0);
    assert_eq!(standing.set_armour(50.0), None);
    standing.respawn();
    assert_eq!(standing.armour(), 0.0);
    // A resource's health of 0 takes it too.
    standing.set_armour(40.0);
    assert_eq!(standing.set(0.0, now), Some((0.0, true)));
    assert_eq!(standing.armour(), 0.0);
    // And so does the server's killing blow, whatever armour was left.
    let mut standing = Standing::default();
    standing.observe(pose(10, 0), (now, 0), false);
    standing.set_armour(5.0);
    let dealt = standing.harm(100.0, None, 0, now);
    assert_eq!((dealt.health, dealt.armour, dealt.killed), (0.0, 0.0, true));
    assert_eq!(standing.armour(), 0.0);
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
fn resources_set_damage_and_teams() {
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
}

#[test]
fn a_resource_s_fight_rules_go_when_it_stops() {
    use romevi_script::FightRule;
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

#[test]
fn an_invincible_player_s_game_cannot_lower_the_kept_health_but_its_death_counts() {
    let start = Instant::now();
    let mut standing = Standing::default();
    standing.observe(pose(150, 0), (start, 0), true);
    assert_eq!(shown(&standing), 150);
    // Lower: not taken.
    standing.observe(pose(40, 0), (later(start, 1.0), 1000), true);
    assert_eq!(shown(&standing), 150);
    // Higher rises as always.
    standing.observe(pose(200, 0), (later(start, 2.0), 2000), true);
    assert_eq!(shown(&standing), 155);
    // Made hurtable again: the game's lower health counts at once.
    standing.observe(pose(40, 0), (later(start, 3.0), 3000), false);
    assert_eq!(shown(&standing), 40);
    assert!(
        standing
            .observe(pose(0, action::DEAD), (later(start, 4.0), 4000), true)
            .is_some()
    );
}
