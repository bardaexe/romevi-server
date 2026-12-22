// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every static of the in-game crates, with what a switch does with it (`statics.tsv`): put back
//! by a part of the switch, kept for the game run, or one per OS thread. A static added without
//! a row fails these tests, so nothing of a server is kept past a switch by accident.

use std::collections::BTreeMap;

use super::inventory::PARTS;

/// The table: `kind`, the part or why, the pin's line, by tabs; `#` lines are notes.
const TABLE: &str = include_str!("statics.tsv");
/// The pin the table follows.
const PIN: &str = include_str!("../../../../../docs/design/refactor/pins/statics.txt");

/// What a switch does with a static.
#[derive(Debug, PartialEq, Eq)]
enum Kind<'a> {
    /// A server's: the part named puts it back.
    Server(&'a str),
    /// Kept for the game run, and why.
    Run(&'a str),
    /// One per OS thread, and why.
    Thread(&'a str),
}

fn rows() -> Vec<(Kind<'static>, &'static str)> {
    TABLE
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let mut fields = line.splitn(3, '\t');
            let (kind, what, pin) = (
                fields.next().unwrap_or_default(),
                fields.next().unwrap_or_default(),
                fields.next().unwrap_or_default(),
            );
            let kind = match kind {
                "server" => Kind::Server(what),
                "run" => Kind::Run(what),
                "thread" => Kind::Thread(what),
                other => panic!("no such kind {other:?} in {line:?}"),
            };
            (kind, pin)
        })
        .collect()
}

/// How many times each line occurs.
fn counted<'a>(lines: impl Iterator<Item = &'a str>) -> BTreeMap<&'a str, usize> {
    let mut counts = BTreeMap::new();
    for line in lines {
        *counts.entry(line).or_default() += 1;
    }
    counts
}

#[test]
fn every_static_of_the_pin_has_a_row_and_every_row_a_static() {
    let pinned = counted(
        PIN.lines()
            .map(str::trim_end)
            .filter(|line| !line.is_empty()),
    );
    let listed = counted(rows().into_iter().map(|(_, pin)| pin));
    let missing: Vec<_> = pinned
        .iter()
        .filter(|&(line, count)| listed.get(line) != Some(count))
        .collect();
    let extra: Vec<_> = listed
        .iter()
        .filter(|&(line, count)| pinned.get(line) != Some(count))
        .collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "statics.tsv and the pin differ: without a row {missing:#?}; rows without a static \
         {extra:#?}"
    );
}

#[test]
fn every_server_static_is_put_back_by_a_part_of_the_switch() {
    for (kind, pin) in rows() {
        if let Kind::Server(part) = kind {
            assert!(
                PARTS.iter().any(|known| known.name == part),
                "{pin}: no part {part:?} in the switch"
            );
        }
    }
}

#[test]
fn every_row_says_why() {
    for (kind, pin) in rows() {
        let why = match kind {
            Kind::Server(why) | Kind::Run(why) | Kind::Thread(why) => why,
        };
        assert!(!why.trim().is_empty(), "{pin}: no reason");
    }
}
