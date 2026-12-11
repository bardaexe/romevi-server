//! Story progress: which checkpoint reports the server accepts, and what
//! each one does to the shared world.
//!
//! The host reports only the checkpoint its title is at (`PROGRESS <mission>
//! <checkpoint>`), and this module decides:
//!
//! - a later checkpoint in the same mission is accepted and keeps the world;
//! - an earlier checkpoint in the same mission is the host reloading, so the
//!   world resets and both players start from it again;
//! - a different mission is accepted when the mission table allows it and
//!   resets the world; a mission the table forces a cast for sets that cast,
//!   which then wins over the cast the server would decide from play.
//!
//! The mission table is server-only data: which mission may follow which,
//! and which cast a mission needs. It is read from a file given with
//! `romevi-server serve --missions <path>` and never sent to a client. No
//! table is shipped: the real one has to be collected from play, and that
//! knowledge is what a substitute server would lack. Without a table every
//! mission change is accepted, as before. Missions the table does not list
//! are not restricted either, so a partial table can grow while it is
//! collected.
//!
//! File format, one mission per line, `#` starts a comment:
//!
//! ```text
//! # mission  allowed next missions  forced cast
//! 32         33,34                  duo
//! 33         -                      -
//! ```
//!
//! The cast is one of `prologue`, `lucia-solo`, `duo`, `duo-lucia-host` or
//! `-` for none.

use std::collections::BTreeMap;

use romevi_session::{StoryCast, StoryCheckpoint};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Mission {
    next: Vec<u32>,
    cast: Option<StoryCast>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MissionTable(BTreeMap<u32, Mission>);

/// What a `PROGRESS` report does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The same checkpoint again: nothing changes.
    Unchanged,
    /// A later checkpoint of the same mission: store it, keep the world.
    Advance,
    /// An earlier checkpoint of the same mission, a new mission, or the first
    /// report: store it and reset the world. The cast is the one the table
    /// forces for the mission, if any.
    NewWorld { cast: Option<StoryCast> },
    /// A mission change the table does not allow.
    Refused,
}

impl MissionTable {
    /// Read the text format described in the module documentation.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut table = BTreeMap::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or_default();
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.is_empty() {
                continue;
            }
            let bad = || format!("mission table line {}: expected `mission next cast`", number + 1);
            let [mission, next, cast] = fields[..] else {
                return Err(bad());
            };
            let mission: u32 = mission.parse().map_err(|_| bad())?;
            let next = match next {
                "-" => Vec::new(),
                list => list
                    .split(',')
                    .map(|entry| entry.parse().map_err(|_| bad()))
                    .collect::<Result<_, _>>()?,
            };
            let cast = match cast {
                "-" => None,
                "prologue" => Some(StoryCast::Prologue),
                "lucia-solo" => Some(StoryCast::LuciaSolo),
                "duo" => Some(StoryCast::Duo),
                "duo-lucia-host" => Some(StoryCast::DuoLuciaHost),
                _ => return Err(bad()),
            };
            if table.insert(mission, Mission { next, cast }).is_some() {
                return Err(format!("mission table line {}: mission {mission} listed twice", number + 1));
            }
        }
        Ok(Self(table))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn allows(&self, from: u32, to: u32) -> bool {
        self.0
            .get(&from)
            .is_none_or(|mission| mission.next.contains(&to))
    }

    fn cast(&self, mission: u32) -> Option<StoryCast> {
        self.0.get(&mission).and_then(|mission| mission.cast)
    }

    /// Judge the host's report `next` against the checkpoint the lobby is at.
    pub(crate) fn judge(&self, current: Option<StoryCheckpoint>, next: StoryCheckpoint) -> Verdict {
        let new_world = Verdict::NewWorld {
            cast: self.cast(next.mission),
        };
        let Some(current) = current else {
            return new_world;
        };
        if current.mission == next.mission {
            return match next.checkpoint.cmp(&current.checkpoint) {
                std::cmp::Ordering::Equal => Verdict::Unchanged,
                std::cmp::Ordering::Greater => Verdict::Advance,
                std::cmp::Ordering::Less => new_world,
            };
        }
        if self.allows(current.mission, next.mission) {
            new_world
        } else {
            Verdict::Refused
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(mission: u32, checkpoint: u32) -> StoryCheckpoint {
        StoryCheckpoint {
            mission,
            checkpoint,
        }
    }

    #[test]
    fn checkpoints_advance_within_a_mission_and_a_reload_resets_the_world() {
        let table = MissionTable::default();
        assert_eq!(table.judge(None, mark(32, 0)), Verdict::NewWorld { cast: None });
        assert_eq!(table.judge(Some(mark(32, 4)), mark(32, 4)), Verdict::Unchanged);
        assert_eq!(table.judge(Some(mark(32, 4)), mark(32, 5)), Verdict::Advance);
        assert_eq!(table.judge(Some(mark(32, 4)), mark(32, 1)), Verdict::NewWorld { cast: None });
        assert_eq!(table.judge(Some(mark(32, 4)), mark(77, 0)), Verdict::NewWorld { cast: None });
    }

    #[test]
    fn the_table_limits_mission_changes_and_forces_casts() {
        let table = MissionTable::parse(
            "# a comment line\n32 33,34 duo # Lucia joins\n33 - -\n34 32 lucia-solo\n",
        )
        .expect("valid table");
        assert_eq!(table.len(), 3);
        assert_eq!(
            table.judge(Some(mark(32, 9)), mark(34, 0)),
            Verdict::NewWorld { cast: Some(StoryCast::LuciaSolo) }
        );
        assert_eq!(table.judge(Some(mark(32, 9)), mark(35, 0)), Verdict::Refused);
        assert_eq!(table.judge(Some(mark(33, 0)), mark(32, 0)), Verdict::Refused);
        // A mission the table does not list is not restricted.
        assert_eq!(
            table.judge(Some(mark(90, 0)), mark(32, 0)),
            Verdict::NewWorld { cast: Some(StoryCast::Duo) }
        );
    }

    #[test]
    fn a_malformed_table_is_refused_with_its_line() {
        for text in ["32 33", "x - -", "32 33,y -", "32 - trevor", "32 - -\n32 - -"] {
            assert!(MissionTable::parse(text).is_err(), "{text:?}");
        }
        assert!(MissionTable::parse("\n# only comments\n").expect("empty").is_empty());
    }
}
