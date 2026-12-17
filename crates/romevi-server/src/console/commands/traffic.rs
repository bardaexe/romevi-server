// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `status`'s lines of what the server sent and received, by lane.
use crate::app::Hub;

/// Bytes in a kilobyte, as `status` counts them.
const KILO: u64 = 1000;
/// The units `status` writes byte counts in, each [`KILO`] times the one before.
const UNITS: [&str; 4] = ["B", "kB", "MB", "GB"];
/// The column a `status` line's value starts at.
const LABEL_COLUMN: usize = 12;

/// A lane's name, its bytes sent and its bytes received.
type Count = (&'static str, u64, u64);

/// A side of the traffic: its label, and how to read it from a lane's count.
type Side = (&'static str, fn(&Count) -> u64);

/// `status`'s lines of what each lane sent and received since the server started, `up` seconds
/// ago, and how many still players' poses views held back.
pub(super) fn traffic_lines(shared: &Hub, up: u64) -> Vec<String> {
    let counted: Vec<Count> = shared
        .traffic
        .read()
        .into_iter()
        .map(|counted| (counted.lane.name(), counted.sent, counted.received))
        .collect();
    lines(&counted, shared.traffic.held_count(), up)
}

/// The lines for `counted` (each lane's name, bytes sent, bytes received), `held` poses held
/// back and `up` seconds: a lane that carried nothing is left out.
fn lines(counted: &[Count], held: u64, up: u64) -> Vec<String> {
    let sides: [Side; 2] = [("sent", |count| count.1), ("received", |count| count.2)];
    let mut out = Vec::new();
    for (label, side) in sides {
        let total: u64 = counted.iter().map(side).sum();
        if total == 0 {
            continue;
        }
        let lanes: Vec<String> = counted
            .iter()
            .filter(|count| side(count) > 0)
            .map(|count| format!("{} {}", count.0, bytes(side(count))))
            .collect();
        out.push(format!(
            "  {label:<LABEL_COLUMN$}{}, {}/s on average · {}",
            bytes(total),
            bytes(total / up.max(1)),
            lanes.join(" · ")
        ));
    }
    if held > 0 {
        out.push(format!(
            "  {:<LABEL_COLUMN$}{held} poses of players standing still, shown as they were a moment before",
            "held back"
        ));
    }
    out
}

/// `count` bytes in the largest unit that keeps it at 1 or more, with one decimal past bytes.
fn bytes(count: u64) -> String {
    let mut value = count as f64;
    let mut unit = 0;
    while value >= KILO as f64 && unit + 1 < UNITS.len() {
        value /= KILO as f64;
        unit += 1;
    }
    if unit == 0 {
        format!("{count} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_names_each_lane_that_carried_something() {
        let counted = [
            ("players", 8_100_000, 900_000),
            ("entities", 2_000_000, 0),
            ("voice", 0, 0),
            ("files", 512, 40),
        ];
        let lines = lines(&counted, 12, 100);
        assert_eq!(
            lines,
            [
                "  sent        10.1 MB, 101.0 kB/s on average · players 8.1 MB · entities 2.0 MB · files 512 B",
                "  received    900.0 kB, 9.0 kB/s on average · players 900.0 kB · files 40 B",
                "  held back   12 poses of players standing still, shown as they were a moment before",
            ]
        );
        // A server that carried nothing yet says nothing.
        assert!(super::lines(&[("players", 0, 0)], 0, 0).is_empty());
        assert_eq!(bytes(999), "999 B");
        assert_eq!(bytes(1000), "1.0 kB");
        assert_eq!(bytes(3_400_000_000_000), "3400.0 GB");
    }
}
