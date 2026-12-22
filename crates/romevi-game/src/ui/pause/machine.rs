// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pause menu's state machine, read for the log: which states it has, which event leads where,
//! and what a state does. The layout was read in a memory dump of this build.

use super::memory::Memory;

/// In a UI app: its machine. In the machine: its first state.
const APP_MACHINE: u64 = 0x68;
const FIRST_STATE: u64 = 0x58;
/// The machine's virtual table and a state's, from the image base.
const MACHINE_CLASS: u64 = 0x658_DE48;
const STATE_CLASS: u64 = 0x658_DE90;
/// A state: its inner states (an array of pointers, and how many), its name, its events (a hash
/// table: how many groups, how many events, where) and its action.
const INNER: u64 = 0x18;
const INNER_COUNT: u64 = 0x20;
const NAME: u64 = 0x28;
const EVENT_GROUPS: u64 = 0x30;
const EVENT_COUNT: u64 = 0x34;
const EVENTS: u64 = 0x38;
const ACTION: u64 = 0x40;
/// A group of the hash table: a mark for each of its places ([`EMPTY`] and above: none there),
/// then the places.
const PLACES: u64 = 16;
const EMPTY: u8 = 0x80;
const PLACE_BYTES: u64 = 0xB8;
/// In a place, after the event: the state it leads to.
const PLACE_TARGET: u64 = 0x20;
/// The fields of an action that say what it does, 32 bits each (for "push a page": the page and
/// its argument).
const ACTION_FIELDS: [u64; 2] = [0x20, 0x28];
/// The bytes of a pointer in the array of inner states.
const POINTER: u64 = 8;
/// Bounds: a machine past them is not believed.
const DEEPEST: usize = 10;
const MOST_STATES: usize = 128;
const MOST_INNER: u16 = 32;
const MOST_GROUPS: u32 = 8;

/// One state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub name: u32,
    pub depth: usize,
    /// Each event it knows, and the state it leads to.
    pub events: Vec<(u32, u32)>,
    /// The events the table says it holds: more than `events` when some could not be read.
    pub event_count: u32,
    /// Its action's class, from the image base, and the action's fields.
    pub action: Option<(u64, [u32; 2])>,
}

/// The states of the machine of the app at `app`, each before its inner ones.
pub fn read(memory: &impl Memory, base: u64, app: u64) -> Vec<State> {
    let mut states = Vec::new();
    if let Some(machine) = memory.pointer(app + APP_MACHINE)
        && memory.u64(machine) == Some(base + MACHINE_CLASS)
    {
        state(memory, base, machine + FIRST_STATE, 0, &mut states);
    }
    states
}

fn state(memory: &impl Memory, base: u64, at: u64, depth: usize, out: &mut Vec<State>) {
    if depth >= DEEPEST || out.len() >= MOST_STATES || memory.u64(at) != Some(base + STATE_CLASS) {
        return;
    }
    let action = memory.pointer(at + ACTION).and_then(|action| {
        let class = memory.pointer(action)?.checked_sub(base)?;
        let field = |offset| memory.u32(action + offset).unwrap_or(0);
        Some((class, ACTION_FIELDS.map(field)))
    });
    out.push(State {
        name: memory.u32(at + NAME).unwrap_or(0),
        depth,
        events: events(memory, at),
        event_count: memory.u32(at + EVENT_COUNT).unwrap_or(0),
        action,
    });
    let inner = memory
        .u16(at + INNER_COUNT)
        .filter(|&count| count <= MOST_INNER)
        .unwrap_or(0);
    let Some(array) = memory.pointer(at + INNER) else {
        return;
    };
    for index in 0..u64::from(inner) {
        if let Some(inner) = memory.pointer(array + index * POINTER) {
            state(memory, base, inner, depth + 1, out);
        }
    }
}

fn events(memory: &impl Memory, at: u64) -> Vec<(u32, u32)> {
    let mut events = Vec::new();
    let groups = memory
        .u32(at + EVENT_GROUPS)
        .filter(|&groups| groups <= MOST_GROUPS)
        .unwrap_or(0);
    let Some(table) = memory.pointer(at + EVENTS) else {
        return events;
    };
    for group in 0..u64::from(groups) {
        let group = table + group * (PLACES + PLACES * PLACE_BYTES);
        for index in 0..PLACES {
            if memory.u8(group + index).is_none_or(|mark| mark >= EMPTY) {
                continue;
            }
            let place = group + PLACES + index * PLACE_BYTES;
            if let (Some(event), Some(target)) =
                (memory.u32(place), memory.u32(place + PLACE_TARGET))
            {
                events.push((event, target));
            }
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::super::memory::Made;
    use super::*;

    const BASE: u64 = 0x1_4000_0000;
    const APP: u64 = 0x2_0000;
    const MACHINE: u64 = 0x3_0000;

    fn put_state(memory: &mut Made, at: u64, name: u32, inner: &[u64], events: &[(u32, u32)]) {
        memory.put_u64(at, BASE + STATE_CLASS);
        memory.put_u32(at + NAME, name);
        memory.put_u64(at + INNER, at + 0x1000);
        memory.put_u16(at + INNER_COUNT, inner.len() as u16);
        for (index, inner) in inner.iter().enumerate() {
            memory.put_u64(at + 0x1000 + index as u64 * POINTER, *inner);
        }
        let table = at + 0x2000;
        memory.put_u32(at + EVENT_GROUPS, 1);
        memory.put_u32(at + EVENT_COUNT, events.len() as u32);
        memory.put_u64(at + EVENTS, table);
        memory.put(table, &[EMPTY; PLACES as usize]);
        for (index, (event, target)) in events.iter().enumerate() {
            memory.put(table + index as u64, &[(event & 0x7F) as u8]);
            let place = table + PLACES + index as u64 * PLACE_BYTES;
            memory.put_u32(place, *event);
            memory.put_u32(place + PLACE_TARGET, *target);
        }
        let action = at + 0x4000;
        memory.put_u64(at + ACTION, action);
        memory.put_u64(action, BASE + 0x658_E860);
        memory.put_u32(action + ACTION_FIELDS[0], name + 1);
        memory.put_u32(action + ACTION_FIELDS[1], name + 2);
    }

    fn machine() -> Made {
        let mut memory = Made::default();
        memory.put_u64(APP + APP_MACHINE, MACHINE);
        memory.put_u64(MACHINE, BASE + MACHINE_CLASS);
        memory
    }

    #[test]
    fn states_are_read_with_their_events_and_actions() {
        let mut memory = machine();
        let (first, second) = (MACHINE + FIRST_STATE, 0x5_0000);
        put_state(&mut memory, first, 100, &[second], &[(7, 200), (8, 300)]);
        put_state(&mut memory, second, 200, &[], &[(9, 100)]);
        let states = read(&memory, BASE, APP);
        assert_eq!(states.len(), 2);
        assert_eq!((states[0].name, states[0].depth), (100, 0));
        assert_eq!(states[0].events, [(7, 200), (8, 300)]);
        assert_eq!(states[0].action, Some((0x658_E860, [101, 102])));
        assert_eq!((states[1].name, states[1].depth), (200, 1));
        assert_eq!(states[1].event_count, 1);
    }

    #[test]
    fn a_machine_that_loops_ends() {
        let mut memory = machine();
        let first = MACHINE + FIRST_STATE;
        put_state(&mut memory, first, 100, &[first, first], &[]);
        assert!(read(&memory, BASE, APP).len() <= MOST_STATES);
    }

    #[test]
    fn another_class_is_no_machine() {
        let mut memory = machine();
        memory.put_u64(MACHINE, BASE + STATE_CLASS);
        assert!(read(&memory, BASE, APP).is_empty());
        assert!(read(&memory, BASE, APP + 0x1000).is_empty());
    }
}
