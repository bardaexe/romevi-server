// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The events the server knows (`super::table`): their names, their kinds and how far each is.
use super::table::PROGRAMS;

/// What an event is about: each kind has a switch of the owner's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Crimes,
    Encounters,
    Police,
    Robberies,
    Activities,
}

impl Kind {
    /// Its name, for resources.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Kind::Crimes => "crimes",
            Kind::Encounters => "encounters",
            Kind::Police => "police",
            Kind::Robberies => "robberies",
            Kind::Activities => "activities",
        }
    }

    /// The owner's setting that switches it.
    pub(crate) const fn setting(self) -> &'static str {
        match self {
            Kind::Crimes => "world_events_crimes",
            Kind::Encounters => "world_events_encounters",
            Kind::Police => "world_events_police",
            Kind::Robberies => "robberies",
            Kind::Activities => "activities",
        }
    }
}

/// How far an event is on its way to servers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// It may run. None may yet: the table has none until one was tried.
    #[allow(dead_code)]
    On,
    /// Nobody tried it on a server yet: only a development game starts it.
    Trial,
    /// It waits for work of its own.
    Held,
}

/// One event of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Program {
    /// The game's hash of its name.
    pub(crate) hash: u32,
    /// The game's own name of it.
    pub(crate) name: &'static str,
    pub(crate) kind: Kind,
    state: State,
}

impl Program {
    /// Whether it was tried on a server and may run in any game.
    pub(crate) fn available(&self) -> bool {
        self.state == State::On
    }

    /// Whether a game may run it: the game itself starts one on trial only for development.
    pub(crate) fn may_run(&self) -> bool {
        self.state != State::Held
    }
}

/// One row of the table, as the generator writes it.
pub(super) const fn row(hash: u32, name: &'static str, kind: Kind, state: State) -> Program {
    Program {
        hash,
        name,
        kind,
        state,
    }
}

/// Every event the server knows.
pub(crate) fn every() -> &'static [Program] {
    &PROGRAMS
}

/// The event of the game's own name `name`, if the server knows it.
pub(crate) fn by_name(name: &str) -> Option<&'static Program> {
    PROGRAMS.iter().find(|program| program.name == name)
}

/// The event `hash`, if the server knows it.
pub(crate) fn program(hash: u32) -> Option<&'static Program> {
    PROGRAMS
        .binary_search_by_key(&hash, |program| program.hash)
        .ok()
        .map(|at| &PROGRAMS[at])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table's source, which `tools/events/generate.py` reads.
    const SOURCE: &str = include_str!("../../../../../tools/events/events.tsv");

    #[test]
    fn the_table_is_what_its_source_says() {
        let events: Vec<Vec<&str>> = SOURCE
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| line.split('\t').collect())
            .filter(|row: &Vec<&str>| row[4] == "event")
            .collect();
        assert_eq!(events.len(), PROGRAMS.len(), "run tools/events/generate.py");
        assert!(PROGRAMS.is_sorted_by(|one, next| one.hash < next.hash));
        for row in events {
            let hash = u32::from_str_radix(row[0], 16).unwrap();
            let program = program(hash).unwrap_or_else(|| panic!("{} is missing", row[1]));
            assert_eq!(program.name, row[1]);
            assert_eq!(format!("{:?}", program.kind).to_lowercase(), row[2]);
            let may_run = row[3] == "on" || row[5] == "untried";
            assert_eq!(program.may_run(), may_run, "{}", row[1]);
        }
    }
}
