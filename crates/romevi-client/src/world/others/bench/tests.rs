// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bench's movements over its connections at several frame rates.

use romevi_session::datagram::SPACING;
use std::time::Duration;

use super::measure::{Measured, measure};
use super::network::{BAD, FRIEND, GOOD, Line, WIRELESS};
use super::path::Path;
use super::run::{Setup, What, run};
use super::walker::Stops;

/// A walk, a run and a sprint, in metres a second, and a car.
const WALK: f32 = 1.5;
const RUN: f32 = 4.2;
const SPRINT: f32 = 7.0;
const CAR: f32 = 25.0;
/// The spacing of the syncs a server asks for by default; [`SPACING`] is an older one's.
const FASTER: Duration = Duration::from_millis(25);

/// The movements: a name, the path, and whether it is on foot.
fn movements() -> Vec<(&'static str, Path, bool)> {
    let turns: Vec<_> = (0..8)
        .map(|n| (1.5, RUN, if n % 2 == 0 { 1.6 } else { -1.6 }))
        .collect();
    let stops: Vec<_> = (0..6)
        .flat_map(|_| [(1.5, SPRINT, 0.0), (2.0, 0.0, 0.0)])
        .collect();
    vec![
        // Facing about south-west and nearly north: where a heading read in the wrong unit
        // or turned the long way round shows most.
        (
            "stand",
            Path::made(3.9, &[(3.0, WALK, 0.0), (12.0, 0.0, 0.0)]),
            true,
        ),
        (
            "stand north",
            Path::made(6.2, &[(3.0, WALK, 0.03), (12.0, 0.0, 0.0)]),
            true,
        ),
        ("walk", Path::made(0.8, &[(15.0, WALK, 0.0)]), true),
        ("run", Path::made(0.8, &[(15.0, RUN, 0.0)]), true),
        ("sprint", Path::made(0.8, &[(15.0, SPRINT, 0.0)]), true),
        (
            "hill",
            Path::made(0.8, &[(15.0, RUN, 0.2)]).over([0.15, 0.25]),
            true,
        ),
        // As steep as stairs, down and up.
        (
            "stairs",
            Path::made(0.0, &[(15.0, WALK, 0.4)]).over([0.0, -0.36]),
            true,
        ),
        ("turns", Path::made(0.8, &turns), true),
        ("stop and go", Path::made(0.8, &stops), true),
        (
            "jumps",
            Path::made(0.8, &[(15.0, SPRINT, 0.0)]).jumping(3.0, 0.7, 0.9),
            true,
        ),
        (
            "car",
            Path::made(0.8, &[(6.0, CAR, 0.3), (9.0, CAR, -0.3)]),
            false,
        ),
    ]
}

fn measured((path, on_foot): (&Path, bool), line: Line, theirs: f64, ours: f64) -> Measured {
    measured_at(FASTER, (path, on_foot), line, (theirs, ours))
}

/// [`measured`] with the syncs `spacing` apart.
fn measured_at(
    spacing: Duration,
    (path, on_foot): (&Path, bool),
    line: Line,
    (theirs, ours): (f64, f64),
) -> Measured {
    let setup = Setup {
        path,
        line,
        spacing,
        theirs,
        ours,
        what: if on_foot { What::OnFoot } else { What::Driver },
        settles: on_foot && !path.jumps(),
        stops: Stops::Slowing,
    };
    measure(path, &run(&setup))
}

fn row(name: &str, line: &Line, ours: f64, m: &Measured) {
    println!(
        "{name:<12} {:<15} {ours:>4.0} | {:>5.1} {:>5.0} {:>6.0} | {:>5.2} {:>5.2} | {:>5} {:>6.2} {:>4} | {:>6.2} | {:>6.2} {:>6.0} {:>5.0} | {:>4.1} {:>6.2}",
        line.name,
        m.samples,
        m.delay,
        m.behind,
        m.off,
        m.worst,
        m.jumps,
        m.longest_jump.max(0.0),
        m.puts,
        m.jitter,
        m.strays,
        m.sways,
        m.faces_off,
        m.bobs,
        m.floats,
    );
}

/// The whole table, printed.
#[test]
#[ignore = "prints a table; run by hand"]
fn bench_report() {
    println!(
        "movement     connection       fps |  smp/s delay behind |   off worst | jumps longest puts | jitter | strays  sways faces | bobs floats"
    );
    for (name, path, on_foot) in movements() {
        for line in [GOOD, FRIEND, BAD] {
            for ours in [20.0, 60.0, 165.0] {
                let m = measured((&path, on_foot), line, 60.0, ours);
                row(name, &line, ours, &m);
            }
        }
    }
    let Ok(replay) = std::env::var("MOVEMENT_REPLAY") else {
        return;
    };
    let (file, id) = replay.split_once(';').expect("a file and a player's id");
    let path = Path::recorded(&std::fs::read_to_string(file).expect("the file"), id);
    for line in [GOOD, FRIEND, BAD] {
        for ours in [20.0, 60.0] {
            row(
                "recorded",
                &line,
                ours,
                &measured((&path, true), line, 60.0, ours),
            );
        }
    }
}

/// What the delay report moves: a name, the path, and what goes along it.
fn delayed() -> Vec<(&'static str, Path, What)> {
    let turns: Vec<_> = (0..12)
        .map(|n| (1.0, RUN, if n % 2 == 0 { 1.6 } else { -1.6 }))
        .collect();
    let stops: Vec<_> = (0..7)
        .flat_map(|_| [(1.0, SPRINT, 0.0), (1.0, 0.0, 0.0)])
        .collect();
    // A street: bends at speed, braking for a corner, taking it, and off again.
    let street: Vec<_> = (0..3)
        .flat_map(|_| {
            [
                (1.5, CAR, 0.4),
                (1.0, CAR, -0.5),
                (1.2, 8.0, 0.0),
                (1.3, 8.0, 0.9),
            ]
        })
        .collect();
    vec![
        ("player runs", Path::made(0.8, &turns), What::OnFoot),
        ("player stops", Path::made(0.8, &stops), What::OnFoot),
        ("driver", Path::made(0.8, &street), What::Driver),
        ("vehicle", Path::made(0.8, &street), What::Vehicle),
        ("shared ped", Path::made(0.8, &turns), What::Ped),
    ]
}

/// From the sender's game to the other player's screen: how late things are shown and how far
/// they are from where they truly are, under each connection.
/// `cargo test -p romevi-client delay_report -- --ignored --nocapture` prints it.
#[test]
#[ignore = "prints a table; run by hand"]
fn delay_report() {
    println!(
        "what          connection        smp/s | behind ms | off truth m | off path m  worst | jitter m/s"
    );
    for (name, path, what) in delayed() {
        for (line, spacing) in [GOOD, WIRELESS, FRIEND, BAD]
            .into_iter()
            .flat_map(|line| [SPACING, FASTER].map(|spacing| (line, spacing)))
        {
            let m = measure(
                &path,
                &run(&Setup {
                    path: &path,
                    line,
                    spacing,
                    theirs: 60.0,
                    ours: 60.0,
                    what,
                    settles: what == What::OnFoot,
                    stops: Stops::Slowing,
                }),
            );
            println!(
                "{name:<13} {:<17} {:>5.1} | {:>9.0} | {:>11.2} | {:>10.2} {:>6.2} | {:>10.2}",
                line.name, m.samples, m.behind, m.from_truth, m.off, m.worst, m.jitter,
            );
        }
    }
}

/// Every movement over every connection at every frame rate: no jump, no force, no restlessness.
#[test]
fn no_connection_makes_a_player_jump_or_twitch() {
    for (name, path, on_foot) in movements() {
        for (line, spacing) in [GOOD, FRIEND, BAD]
            .into_iter()
            .flat_map(|line| [SPACING, FASTER].map(|spacing| (line, spacing)))
        {
            for ours in [20.0, 60.0, 165.0] {
                let m = measured_at(spacing, (&path, on_foot), line, (60.0, ours));
                let which = format!("{name}, {}, {spacing:?}, {ours} fps: {m:?}", line.name);
                assert_eq!(m.puts, 0, "{which}");
                assert!(m.strays < 0.1 && m.sways < 10.0, "{which}");
                if on_foot && name != "jumps" {
                    let sloped = name == "hill" || name == "stairs";
                    let most = if sloped { 5.5 } else { 3.0 };
                    assert!(m.bobs < most && m.floats < 0.1, "{which}");
                }
                if on_foot {
                    assert_eq!(m.jumps, 0, "{which}");
                    assert!(m.worst < 1.2, "{which}");
                }
            }
        }
    }
}

/// The delay is what the connection needs and no more.
#[test]
fn a_good_connection_has_almost_no_delay_and_a_slow_one_what_it_takes() {
    let path = Path::made(0.8, &[(15.0, SPRINT, 0.0)]);
    for (line, most_behind) in [(GOOD, 110.0), (FRIEND, 260.0), (BAD, 400.0)] {
        let m = measured((&path, true), line, 60.0, 60.0);
        assert!(m.samples > 17.0, "{}: {m:?}", line.name);
        assert!(m.behind <= most_behind, "{}: {m:?}", line.name);
    }
}

/// A player whose own game runs at 20 frames a second is as even.
#[test]
fn a_slow_game_at_the_other_end_makes_no_jumps() {
    let path = Path::made(0.8, &[(10.0, RUN, 0.4)]);
    let m = measured((&path, true), FRIEND, 20.0, 60.0);
    assert_eq!((m.jumps, m.puts), (0, 0), "{m:?}");
}

/// A ped that does not stop by itself while it is held is stopped soon after its player.
#[test]
fn a_ped_that_does_not_stop_by_itself_stops_with_its_player() {
    let path = Path::made(0.8, &[(4.0, SPRINT, 0.0), (6.0, 0.0, 0.0)]);
    for stops in [Stops::Climbing, Stops::Leaping] {
        for ours in [20.0, 30.0, 45.0, 60.0, 165.0] {
            let setup = Setup {
                path: &path,
                line: GOOD,
                spacing: FASTER,
                theirs: 60.0,
                ours,
                what: What::OnFoot,
                settles: true,
                stops,
            };
            let m = measure(&path, &run(&setup));
            let which = format!("{stops:?}, {ours} fps: {m:?}");
            // One that only walks on is stopped a little over a second after: a last leap or two of
            // 6 cm fall into the time the rest is judged in.
            assert!(m.strays < 0.3 && m.puts == 0, "{which}");
        }
    }
}
