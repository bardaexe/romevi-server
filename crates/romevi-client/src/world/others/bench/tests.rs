// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bench's movements over its connections at several frame rates.

use super::measure::{Measured, measure};
use super::network::{BAD, FRIEND, GOOD, Line};
use super::path::Path;
use super::run::{Setup, run};

/// A walk, a run and a sprint, in metres a second, and a car.
const WALK: f32 = 1.5;
const RUN: f32 = 4.2;
const SPRINT: f32 = 7.0;
const CAR: f32 = 25.0;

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
    let setup = Setup {
        path,
        line,
        theirs,
        ours,
        on_foot,
    };
    measure(path, &run(&setup))
}

fn row(name: &str, line: &Line, ours: f64, m: &Measured) {
    println!(
        "{name:<12} {:<15} {ours:>4.0} | {:>5.1} {:>5.0} {:>6.0} | {:>5.2} {:>5.2} | {:>5} {:>6.2} {:>4} | {:>6.2} | {:>6.2} {:>6.0} {:>5.0}",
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
    );
}

/// The whole table, printed.
#[test]
#[ignore = "prints a table; run by hand"]
fn bench_report() {
    println!(
        "movement     connection       fps |  smp/s delay behind |   off worst | jumps longest puts | jitter | strays  sways faces"
    );
    for (name, path, on_foot) in movements() {
        for line in [GOOD, FRIEND, BAD] {
            for ours in [20.0, 60.0, 165.0] {
                let m = measured((&path, on_foot), line, 60.0, ours);
                row(name, &line, ours, &m);
            }
        }
    }
    let Ok(replay) = std::env::var("ROMEVI_REPLAY") else {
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
