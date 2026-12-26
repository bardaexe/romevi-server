// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// A player's share of a core at full pace, about what was measured.
const PLAYER: f64 = 0.0013;
const LANES: usize = 8;

/// Lanes that serve connections of `each` share of a core.
fn lanes(connections: &[usize], each: f64) -> Vec<LaneLoad> {
    connections
        .iter()
        .map(|connections| LaneLoad {
            connections: *connections,
            // A lane has no more than all of its time.
            share: (*connections as f64 * each).min(1.0),
            longest_wait: Duration::ZERO,
        })
        .collect()
}

/// A server whose loads are looked at again and again.
struct Running {
    balance: Balance,
    connections: Vec<usize>,
    each: f64,
    /// How often connections were moved, and how many in all.
    moved: (usize, usize),
}

impl Running {
    fn new(connections: Vec<usize>, each: f64) -> Self {
        Self {
            balance: Balance::default(),
            connections,
            each,
            moved: (0, 0),
        }
    }

    /// A second passes, in which nobody waited longer than `wait`.
    fn second(&mut self, wait: Duration) {
        let mut loads = lanes(&self.connections, self.each);
        for load in loads.iter_mut().filter(|load| load.connections > 0) {
            load.longest_wait = wait;
        }
        let moves = self.balance.look(&loads);
        self.moved.0 += usize::from(!moves.is_empty());
        for step in moves {
            assert_ne!(step.from, step.to);
            self.connections[step.from] -= step.connections;
            self.connections[step.to] += step.connections;
            self.moved.1 += step.connections;
        }
    }

    fn seconds(&mut self, seconds: usize) {
        for _ in 0..seconds {
            self.second(Duration::ZERO);
        }
    }

    fn awake(&self) -> usize {
        self.connections.iter().filter(|lane| **lane > 0).count()
    }

    fn busiest(&self) -> f64 {
        let loads = lanes(&self.connections, self.each);
        loads.iter().fold(0.0, |most, load| load.share.max(most))
    }
}

/// `players` who came at once, all on the first lane.
fn joined(players: usize) -> Running {
    let mut connections = vec![0; LANES];
    connections[0] = players;
    Running::new(connections, PLAYER)
}

#[test]
fn few_players_need_one_lane_and_many_get_more_before_one_is_busy() {
    for (players, awake) in [(1, 1), (10, 1), (100, 1), (250, 1), (512, 2), (1024, 4)] {
        let mut server = joined(players);
        server.seconds(10);
        assert_eq!(server.awake(), awake, "{players}: {:?}", server.connections);
        assert!(server.busiest() <= LEVEL + EVEN, "{players}");
        assert_eq!(server.connections.iter().sum::<usize>(), players);
    }
}

#[test]
fn a_change_of_lanes_is_one_step_and_then_all_stay() {
    for players in (1..=2048).step_by(31) {
        let mut server = joined(players);
        server.seconds(60);
        // A lane that has no time left does not show how much more there is to do.
        let steps = if players as f64 * PLAYER < 1.0 { 1 } else { 3 };
        assert!(server.moved.0 <= steps, "{players}: {:?}", server.moved);
        // A twentieth more or less work opens one more lane at most, and none is given up.
        let before = server.moved.0;
        for each in [PLAYER * 0.95, PLAYER * 1.05, PLAYER] {
            server.each = each;
            server.seconds(20);
        }
        assert!(
            server.moved.0 <= before + 1,
            "{players}: {:?}",
            server.moved
        );
    }
}

/// The loads are those of the last whole second: right after a move they still tell of before.
#[test]
fn nothing_moves_by_loads_from_before_the_last_move() {
    let mut balance = Balance::default();
    let before = lanes(&[512, 0, 0], PLAYER);
    assert!(!balance.look(&before).is_empty());
    for _ in 0..SETTLING_LOOKS {
        assert!(balance.look(&before).is_empty());
    }
}

#[test]
fn a_long_wait_opens_the_next_lane_and_quiet_seconds_give_it_up() {
    let mut server = joined(200);
    server.seconds(5);
    assert_eq!(server.awake(), 1);
    server.second(LONG_WAIT);
    assert_eq!(server.awake(), 2);
    server.seconds(10);
    assert_eq!(server.awake(), 1);
    // A lane with hardly any work is not what kept them waiting.
    let mut server = joined(20);
    for _ in 0..10 {
        server.second(LONG_WAIT * 10);
    }
    assert_eq!(server.awake(), 1);
}

/// A home PC busy with something else now and then, or a machine with two processors.
#[test]
fn waits_now_and_then_do_not_make_lanes_come_and_go() {
    const TEN_MINUTES: usize = 600;
    for lanes in [1, 2, LANES] {
        for every in [5, 7, 12, 20, 45, 90] {
            let mut connections = vec![0; lanes];
            connections[0] = 200;
            let mut server = Running::new(connections, PLAYER);
            for second in 0..TEN_MINUTES {
                let waited = second % every == 0;
                server.second(if waited { LONG_WAIT } else { Duration::ZERO });
            }
            // One more lane and back for a wait every minute and a half; never more often.
            let most = if lanes == 1 { 0 } else { 16 };
            assert!(
                server.moved.0 <= most,
                "{lanes} lanes, a wait every {every} s: moved {} times",
                server.moved.0
            );
        }
    }
}

#[test]
fn a_full_machine_is_evened_out_and_then_left_alone() {
    let mut server = Running::new(vec![1200, 600], PLAYER);
    server.each = 0.0008;
    server.seconds(10);
    let differ = server.connections[0].abs_diff(server.connections[1]);
    assert!(
        differ as f64 * server.each <= EVEN,
        "{:?}",
        server.connections
    );
    // Every lane as busy as it can be, or just one: there is nowhere to go.
    for full in [vec![900, 900], vec![900], Vec::new()] {
        assert!(Balance::default().look(&lanes(&full, 0.002)).is_empty());
    }
    // One connection that fills a lane cannot be split.
    assert!(Balance::default().look(&lanes(&[1, 0], 0.9)).is_empty());
}

#[test]
fn lanes_empty_from_the_top_when_players_leave() {
    let mut server = joined(1500);
    server.seconds(5);
    assert!(server.awake() > 4);
    for lane in &mut server.connections {
        *lane = (*lane).min(2);
    }
    server.seconds(10);
    assert_eq!(server.awake(), 1, "{:?}", server.connections);
    // Connections that do nothing go down too.
    let mut idle = Running::new(vec![0, 3], 0.0);
    idle.seconds(10);
    assert_eq!(idle.connections, [3, 0]);
}

#[test]
fn a_new_connection_goes_to_the_least_busy_lane_at_work() {
    let mut balance = Balance::default();
    assert_eq!(balance.lane_for_new(&[]), 0);
    assert_eq!(balance.lane_for_new(&lanes(&[200, 0, 0], PLAYER)), 0);
    balance.look(&lanes(&[512, 0, 0], PLAYER));
    assert_eq!(balance.lane_for_new(&lanes(&[256, 250, 0], PLAYER)), 1);
}
