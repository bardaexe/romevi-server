// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's script render targets, as its scripts ask for them: the three natives' handlers
//! watched, so the framework can tell which target the game puts on which entity.
//!
//! | Native | Handler | What is recorded |
//! | --- | --- | --- |
//! | `_ALLOCATE_RENDER_TARGET` | [`ALLOCATE`] | [`Event::Asked`]: its id (the answer) and the size and format asked |
//! | `_UPDATE_RENDER_TARGET_ON_ENTITY` | [`PUT_ON_ENTITY`] | [`Event::Put`]: the entity, the index on it and the target's id |
//! | `_DEALLOCATE_RENDER_TARGET` | [`DEALLOCATE`] | [`Event::Freed`]: the target's id |
//!
//! Each handler is detoured once, while the runtime attaches the framework ([`install`]), and
//! only after two checks: the native's own 64-bit id stands in the handler's first
//! [`HASH_WITHIN`] bytes (the way every handler names itself, `crate::natives::identifies`),
//! and its first bytes are whole instructions that can run anywhere ([`prologue::movable`]), or a
//! runtime's jump there. Any other bytes: nothing is detoured, and [`supported`] says no.
//!
//! The detours only **record**: they read the native's argument cells with the runtime's guarded
//! reads (before the game's code runs, and its answer after), push one [`Event`] into a bounded
//! queue that never waits ([`queue`]), and call nothing of the game's themselves. A panic is
//! caught and the call goes on. Nothing is recorded until the framework [`listen`]s. The
//! framework drains the queue in its frame ([`drain`]) and makes sense of it there.
//!
//! Where the cells are (`(width, height, format, flag) -> id`; `(entity: two cells, index, id)`;
//! `(id)`) is read from the natives' table and needs checking in the game
//! (`docs/design/GAME-HOOKS.md`).

pub mod cells;
mod handlers;
mod install;
pub mod prologue;
mod queue;

pub use cells::Event;
pub use install::{Hooked, entry, install, supported};
pub use queue::{dropped, listen, listening};

/// One native the framework watches: its name for the log, the 64-bit id its handler embeds,
/// and where its handler is. From the natives' table (`romevi-natives/data/natives.tsv`, game
/// build 1.0.2.1); a test of the framework holds them equal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handler {
    pub name: &'static str,
    pub id: u64,
    pub offset: u64,
}

/// `_ALLOCATE_RENDER_TARGET`.
pub const ALLOCATE: Handler = Handler {
    name: "_ALLOCATE_RENDER_TARGET",
    id: 0x1C97_BB4B_5767_1734,
    offset: 0x3C0_52D0,
};
/// `_UPDATE_RENDER_TARGET_ON_ENTITY`.
pub const PUT_ON_ENTITY: Handler = Handler {
    name: "_UPDATE_RENDER_TARGET_ON_ENTITY",
    id: 0x8322_B519_6D98_C143,
    offset: 0x3C1_7F90,
};
/// `_DEALLOCATE_RENDER_TARGET`.
pub const DEALLOCATE: Handler = Handler {
    name: "_DEALLOCATE_RENDER_TARGET",
    id: 0xB349_B422_3936_5CDF,
    offset: 0x3C0_6EF0,
};

/// The three, in the order they are detoured.
pub const HANDLERS: [Handler; 3] = [ALLOCATE, PUT_ON_ENTITY, DEALLOCATE];

/// The handler's first bytes searched for the native's id: its first kilobyte, as a call by
/// handler checks it (`crate::natives::invoke`).
pub const HASH_WITHIN: usize = 1024;

/// What the game said since the last call, oldest first.
pub fn drain() -> Vec<Event> {
    queue::drain()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The natives' table this build's knowledge comes from.
    const TABLE: &str = include_str!("../../../romevi-natives/data/natives.tsv");

    #[test]
    fn the_handlers_are_the_natives_table_s() {
        for handler in HANDLERS {
            let row = TABLE
                .lines()
                .map(|line| line.split('\t').collect::<Vec<_>>())
                .find(|columns| columns.get(3) == Some(&handler.name))
                .unwrap_or_else(|| panic!("{} is in the table", handler.name));
            assert_eq!(
                u64::from_str_radix(row[0], 16),
                Ok(handler.id),
                "{}",
                handler.name
            );
            assert_eq!(
                u64::from_str_radix(row[1], 16),
                Ok(handler.offset),
                "{}",
                handler.name
            );
        }
    }
}
