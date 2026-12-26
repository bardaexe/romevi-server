// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events and activities as script programs: which there are
//! ([`event_table`](super::event_table)), and which this game may run now.
//!
//! The game's own chooser asks to start an event through the start hook
//! (`crate::hooks::starts`), as often as every frame. The hook answers at once from what the
//! server said last ([`Word`], told by [`tell`]): this game may host, the event's kind is on and
//! nobody runs it at that place. The game hosts one event at a time; the programs that event
//! starts itself ([`Role::Helper`]) run with it. A program that is not in the table never starts.
//!
//! Free roam leaves the hosted event's threads alone ([`keeps`]) until it is told to leave
//! ([`leave`]); then it asks them to exit and ends them, as any other script (`super::story`).

use std::sync::{Mutex, MutexGuard};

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

/// How far a program is on its way to servers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// It may start.
    On,
    /// Nobody tried it on a server yet: only the development probe's word `events` lets it start.
    Trial,
    /// It waits for work of its own.
    Held,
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
    pub state: State,
}

/// One row of the table, as the generator writes it.
pub(super) const fn row(
    hash: u32,
    name: &'static str,
    kind: Kind,
    role: Role,
    state: State,
) -> Program {
    Program {
        hash,
        name,
        kind,
        role,
        state,
    }
}

/// The program `hash`, if the table has it.
pub fn program(hash: u32) -> Option<&'static Program> {
    PROGRAMS
        .binary_search_by_key(&hash, |program| program.hash)
        .ok()
        .map(|at| &PROGRAMS[at])
}

/// What the server said last, as the hook needs it. Nothing said: this game hosts nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Word {
    /// This game may host an event now.
    pub may_host: bool,
    /// The settings of the kinds that are on for this player ([`Kind::setting`]).
    pub kinds: Vec<&'static str>,
    /// The places taken: a program and its entry each.
    pub held: Vec<(u32, u32)>,
}

/// The event this game hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hosted {
    pub program: &'static Program,
    /// Which of its places.
    pub entry: u32,
    /// Its thread.
    pub thread: u32,
    /// It is to leave: free roam ends it.
    pub leaving: bool,
}

/// What the hook decides from.
#[derive(Debug)]
struct Policy {
    word: Word,
    hosted: Option<Hosted>,
}

impl Policy {
    const fn new() -> Self {
        Self {
            word: Word {
                may_host: false,
                kinds: Vec::new(),
                held: Vec::new(),
            },
            hosted: None,
        }
    }

    /// Whether `program` may start at `entry` now; `trial`: those not tried yet too.
    fn may_start(&self, program: &Program, entry: u32, trial: bool) -> bool {
        let ready = match program.state {
            State::On => true,
            State::Trial => trial,
            State::Held => false,
        };
        ready
            && match (program.role, &self.hosted) {
                (Role::Helper, Some(hosted)) => !hosted.leaving,
                (Role::Event, None) => {
                    self.word.may_host
                        && self.word.kinds.contains(&program.kind.setting())
                        && !self.word.held.contains(&(program.hash, entry))
                }
                _ => false,
            }
    }

    /// Whether free roam leaves the threads of `program` alone.
    fn keeps(&self, program: &Program) -> bool {
        self.hosted.is_some_and(|hosted| {
            !hosted.leaving && (program.hash == hosted.program.hash || program.role == Role::Helper)
        })
    }

    /// The game started `program` at `entry` as `thread`.
    fn started(&mut self, program: &'static Program, entry: u32, thread: u32) {
        if self.hosted.is_none() && program.role == Role::Event && thread != 0 {
            self.hosted = Some(Hosted {
                program,
                entry,
                thread,
                leaving: false,
            });
        }
    }
}

static POLICY: Mutex<Policy> = Mutex::new(Policy::new());

fn policy() -> MutexGuard<'static, Policy> {
    POLICY.lock().unwrap_or_else(|e| e.into_inner())
}

/// From the start hook: whether the script `hash` may start at `entry` as a street event.
pub fn may_start(hash: u32, entry: u32) -> bool {
    program(hash).is_some_and(|program| policy().may_start(program, entry, crate::probe::events()))
}

/// Whether free roam leaves the script `hash` alone as (a part of) the hosted event.
pub fn keeps(hash: u32) -> bool {
    program(hash).is_some_and(|program| policy().keeps(program))
}

/// From the start hook: the game started the script `hash` at `entry` as `thread` (0: it did
/// not).
pub fn started(hash: u32, entry: u32, thread: u32) {
    if let Some(program) = program(hash) {
        policy().started(program, entry, thread);
    }
}

/// What the server said, from now on.
pub fn tell(word: Word) {
    policy().word = word;
}

/// The event this game hosts.
pub fn hosted() -> Option<Hosted> {
    policy().hosted
}

/// The hosted event is to leave.
pub fn leave() {
    if let Some(hosted) = &mut policy().hosted {
        hosted.leaving = true;
    }
}

/// The hosted event's thread is gone: another may start.
pub fn over() {
    policy().hosted = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table's source, which `tools/events/generate.py` reads.
    const SOURCE: &str = include_str!("../../../../tools/events/events.tsv");
    /// The opening mission and the script that runs the story.
    const STORY_PROGRAMS: [u32; 2] = [0x72E7_3A29, super::super::HOST_SCRIPT_HASH];
    const CAR_CRASH: u32 = 0x7270_8A7D;
    const PLACE: u32 = 0x5003_AFC3;
    const OTHER_PLACE: u32 = 0x2A4A_8C16;
    const HELPER: Program = Program {
        role: Role::Helper,
        ..EVENT
    };
    const EVENT: Program = row(1, "event", Kind::Crimes, Role::Event, State::On);

    fn allowed() -> Policy {
        Policy {
            word: Word {
                may_host: true,
                kinds: vec!["world_events_crimes", "world_events_encounters"],
                held: vec![(CAR_CRASH, OTHER_PLACE)],
            },
            hosted: None,
        }
    }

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
            let state = match (row[3], row[5]) {
                ("on", _) => State::On,
                (_, "untried") => State::Trial,
                _ => State::Held,
            };
            assert_eq!((program.name, program.state), (row[1], state));
            assert_eq!(format!("{:?}", program.kind).to_lowercase(), row[2]);
            assert_eq!(program.role == Role::Helper, row[4] == "helper");
        }
    }

    #[test]
    fn a_program_is_found_by_its_hash_and_the_story_is_not_there() {
        assert!(PROGRAMS.is_sorted_by(|one, next| one.hash < next.hash));
        let crash = program(CAR_CRASH).unwrap();
        assert_eq!((crash.name, crash.kind), ("carcrash", Kind::Encounters));
        for hash in STORY_PROGRAMS {
            assert_eq!(program(hash), None);
            assert!(!may_start(hash, 0) && !keeps(hash));
        }
    }

    #[test]
    fn nothing_is_on_before_it_was_tried() {
        assert!(PROGRAMS.iter().all(|program| program.state != State::On));
        let crash = program(CAR_CRASH).unwrap();
        assert!(!allowed().may_start(crash, PLACE, false));
        assert!(allowed().may_start(crash, PLACE, true), "with the probe");
    }

    #[test]
    fn an_event_starts_only_as_the_server_said() {
        let crash = Program {
            state: State::On,
            ..*program(CAR_CRASH).unwrap()
        };
        assert!(allowed().may_start(&crash, PLACE, false));
        assert!(!allowed().may_start(&crash, OTHER_PLACE, false), "taken");
        assert!(!Policy::new().may_start(&crash, PLACE, false), "not told");
        let mut kind_off = allowed();
        kind_off.word.kinds = vec!["world_events_crimes"];
        assert!(!kind_off.may_start(&crash, PLACE, false));
        let mut not_now = allowed();
        not_now.word.may_host = false;
        assert!(!not_now.may_start(&crash, PLACE, false));
        let held = Program {
            state: State::Held,
            ..crash
        };
        assert!(!allowed().may_start(&held, PLACE, true));
    }

    #[test]
    fn one_event_is_hosted_at_a_time_with_its_helpers() {
        static CRASH: Program = row(CAR_CRASH, "carcrash", Kind::Crimes, Role::Event, State::On);
        let mut policy = allowed();
        assert!(!policy.may_start(&HELPER, PLACE, false), "no event runs");
        policy.started(&CRASH, PLACE, 0);
        assert_eq!(policy.hosted, None, "the game started nothing");
        policy.started(&CRASH, PLACE, 9);
        assert_eq!(policy.hosted.map(|hosted| hosted.thread), Some(9));
        assert!(!policy.may_start(&EVENT, PLACE, false), "one at a time");
        assert!(policy.may_start(&HELPER, PLACE, false));
        assert!(policy.keeps(&CRASH) && policy.keeps(&HELPER) && !policy.keeps(&EVENT));
        policy.hosted.as_mut().unwrap().leaving = true;
        assert!(!policy.keeps(&CRASH) && !policy.keeps(&HELPER));
        assert!(!policy.may_start(&HELPER, PLACE, false));
    }
}
