// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events and activities as script programs: which there are
//! ([`event_table`](super::event_table)), and what is known of each. A program that is not in
//! the table never starts in free roam. None is on yet.

use super::event_table::PROGRAMS;

/// What a program is about: each kind has a switch of the server's owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Crimes,
    Encounters,
    Police,
    Robberies,
    Activities,
}

impl Kind {
    /// The server setting that switches it.
    pub fn setting(self) -> &'static str {
        match self {
            Kind::Crimes => "world_events_crimes",
            Kind::Encounters => "world_events_encounters",
            Kind::Police => "world_events_police",
            Kind::Robberies => "robberies",
            Kind::Activities => "activities",
        }
    }
}

/// Who starts a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The game's own chooser.
    Event,
    /// Another event, while it runs.
    Helper,
}

/// One program of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Program {
    /// The game's hash of its name.
    pub hash: u32,
    /// The game's own name of it.
    pub name: &'static str,
    pub kind: Kind,
    pub role: Role,
    /// Whether it was tried on a server and may start.
    pub on: bool,
}

/// One row of the table, as the generator writes it.
pub(super) const fn row(
    hash: u32,
    name: &'static str,
    kind: Kind,
    role: Role,
    on: bool,
) -> Program {
    Program {
        hash,
        name,
        kind,
        role,
        on,
    }
}

/// The program `hash`, if the table has it.
pub fn program(hash: u32) -> Option<&'static Program> {
    PROGRAMS
        .binary_search_by_key(&hash, |program| program.hash)
        .ok()
        .map(|at| &PROGRAMS[at])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table's source, which `tools/events/generate.py` reads.
    const SOURCE: &str = include_str!("../../../../tools/events/events.tsv");
    /// The opening mission and the script that runs the story.
    const STORY_PROGRAMS: [u32; 2] = [0x72E7_3A29, super::super::HOST_SCRIPT_HASH];

    #[test]
    fn the_table_is_what_its_source_says() {
        let rows: Vec<Vec<&str>> = SOURCE
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| line.split('\t').collect())
            .collect();
        assert_eq!(rows.len(), PROGRAMS.len(), "run tools/events/generate.py");
        for row in rows {
            let hash = u32::from_str_radix(row[0], 16).unwrap();
            let program = program(hash).unwrap_or_else(|| panic!("{} is missing", row[1]));
            assert_eq!(program.name, row[1]);
            assert_eq!(
                format!("{:?}", program.kind).to_lowercase(),
                row[2],
                "{}",
                row[1]
            );
            assert_eq!(program.on, row[3] == "on", "{}", row[1]);
            assert_eq!(program.role == Role::Helper, row[4] == "helper");
        }
    }

    #[test]
    fn a_program_is_found_by_its_hash_and_the_story_is_not_there() {
        assert!(PROGRAMS.is_sorted_by(|one, next| one.hash < next.hash));
        let crash = program(0x7270_8A7D).unwrap();
        assert_eq!((crash.name, crash.kind), ("carcrash", Kind::Encounters));
        for hash in STORY_PROGRAMS {
            assert_eq!(program(hash), None);
        }
    }

    #[test]
    fn nothing_is_on_before_it_was_tried() {
        assert!(PROGRAMS.iter().all(|program| !program.on));
    }
}
