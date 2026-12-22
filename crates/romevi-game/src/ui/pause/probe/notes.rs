// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the hooks note, as numbers, and the lines the log gets from them.

use super::super::memory::Memory;
use super::super::ring::{Record, WORDS};

/// The time since the accept button, when it was not pressed yet.
pub const NEVER: u64 = u64::MAX;
/// The words of a raw piece of a widget one record holds.
pub const RAW_WORDS: usize = 9;
/// The callers kept for a container's making.
pub const CALLERS: usize = 6;
/// The most characters of a text shown in the log.
const MOST_SHOWN: usize = 60;

/// One thing a hook saw. `since` is the milliseconds since the accept button ([`NEVER`]: not
/// pressed yet).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// A page attached: the root of its widgets, and the pause menu's phase then.
    Page { root: u64, phase: u64 },
    /// A widget of it.
    Widget {
        at: u64,
        depth: u64,
        index: u64,
        class: u64,
        name: u64,
        list_id: u64,
        children: u64,
        label: u64,
    },
    /// The bytes of a widget from `offset`.
    Raw {
        at: u64,
        offset: u64,
        words: [u64; RAW_WORDS],
    },
    /// Who made a container, nearest first, from the image base.
    Built { at: u64, callers: [u64; CALLERS] },
    /// A screen opened.
    Open {
        screen: u64,
        source: u64,
        argument: u64,
        flag: u64,
        since: u64,
    },
    /// An event put on an app's channel.
    Event {
        channel: u64,
        kind: u64,
        index: u64,
        hash: u64,
        since: u64,
    },
    /// An input event on its way to the menu, by its class.
    Input { class: u64, since: u64 },
    /// The accept button on its way to the menu.
    Accept { since: u64 },
    /// A widget got or lost the focus, with the first label of ours in it.
    Focus {
        gained: u64,
        at: u64,
        class: u64,
        label: u64,
    },
    /// A built-in Settings button's function called.
    Button { id: u64, since: u64 },
    /// A tab added to Settings, or kept out by the `only` step.
    Tab {
        id: u64,
        label: u64,
        help: u64,
        template: u64,
        kept_out: u64,
    },
    /// A tab's rows made: the pool's rows in use before and after.
    TabBuilt {
        id: u64,
        sections: u64,
        rows: u64,
        before: u64,
        after: u64,
        capacity: u64,
    },
    /// The reference of a switch (`gauge` 0) or a gauge (its class, 1 to 4), and its value's
    /// first bytes.
    Reference {
        gauge: u64,
        tab: u64,
        words: [u64; 3],
        value: u64,
    },
    /// A text looked up, and where its words are (0: it has none, or it is not a plain text).
    Text { hash: u64, words: u64 },
    /// A row of ours: made, or not for want of room.
    OurRow { index: u64, made: u64 },
}

impl Note {
    /// The note as numbers: its kind, then its fields.
    pub fn record(self) -> Record {
        let mut record = [0; WORDS];
        let mut put = |kind: u64, fields: &[u64]| {
            record[0] = kind;
            record[1..=fields.len()].copy_from_slice(fields);
        };
        match self {
            Self::Page { root, phase } => put(1, &[root, phase]),
            Self::Widget {
                at,
                depth,
                index,
                class,
                name,
                list_id,
                children,
                label,
            } => put(
                2,
                &[at, depth, index, class, name, list_id, children, label],
            ),
            Self::Raw { at, offset, words } => {
                let mut fields = [0; RAW_WORDS + 2];
                fields[..2].copy_from_slice(&[at, offset]);
                fields[2..].copy_from_slice(&words);
                put(3, &fields);
            }
            Self::Built { at, callers } => {
                let mut fields = [0; CALLERS + 1];
                fields[0] = at;
                fields[1..].copy_from_slice(&callers);
                put(4, &fields);
            }
            Self::Open {
                screen,
                source,
                argument,
                flag,
                since,
            } => put(5, &[screen, source, argument, flag, since]),
            Self::Event {
                channel,
                kind,
                index,
                hash,
                since,
            } => put(6, &[channel, kind, index, hash, since]),
            Self::Input { class, since } => put(7, &[class, since]),
            Self::Accept { since } => put(8, &[since]),
            Self::Focus {
                gained,
                at,
                class,
                label,
            } => put(9, &[gained, at, class, label]),
            Self::Button { id, since } => put(10, &[id, since]),
            Self::Tab {
                id,
                label,
                help,
                template,
                kept_out,
            } => put(11, &[id, label, help, template, kept_out]),
            Self::TabBuilt {
                id,
                sections,
                rows,
                before,
                after,
                capacity,
            } => put(12, &[id, sections, rows, before, after, capacity]),
            Self::Reference {
                gauge,
                tab,
                words: [first, second, third],
                value,
            } => put(13, &[gauge, tab, first, second, third, value]),
            Self::Text { hash, words } => put(14, &[hash, words]),
            Self::OurRow { index, made } => put(15, &[index, made]),
        }
        record
    }
}

/// How long ago the accept button was, in words.
fn since(milliseconds: u64) -> String {
    match milliseconds {
        NEVER => "no accept before".into(),
        milliseconds => format!("{milliseconds} ms after accept"),
    }
}

/// An address from the image base when it is in the image, as it is otherwise.
fn place(base: u64, size: u64, address: u64) -> String {
    match address.checked_sub(base) {
        Some(offset) if offset < size => format!("+{offset:#X}"),
        _ => format!("{address:#X}"),
    }
}

/// The text at `words`, cut, for the log.
fn text_at(memory: &impl Memory, words: u64) -> String {
    let mut bytes = Vec::new();
    while bytes.len() < MOST_SHOWN {
        match memory.u8(words + bytes.len() as u64) {
            Some(byte) if byte != 0 => bytes.push(byte),
            _ => break,
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The log's line for a record, with the image at `base`, `size` bytes long.
pub fn line(memory: &impl Memory, base: u64, size: u64, record: &Record) -> String {
    let [kind, a, b, c, d, e, f, g, h, ..] = *record;
    match kind {
        1 => format!("tree of a page at {a:#X} (the pause menu's phase {b})"),
        2 => format!(
            "tree {}{c}: {a:#X} class +{d:#X} name {e:08X} list id {f:08X} children {g} label {h:08X}",
            "  ".repeat(b as usize)
        ),
        3 => {
            let words: Vec<String> = record[3..]
                .iter()
                .map(|word| format!("{word:016X}"))
                .collect();
            format!("raw {a:#X}+{b:#X}: {}", words.join(" "))
        }
        4 => {
            let callers: Vec<String> = record[2..2 + CALLERS]
                .iter()
                .map(|caller| format!("+{caller:#X}"))
                .collect();
            format!("container {a:#X} built by {}", callers.join(" "))
        }
        5 => format!(
            "open screen {a:08X} from {b:08X} argument {c:08X} flag {d}, {}",
            since(e)
        ),
        6 => format!(
            "event on channel {a:08X}: type {b:08X} index {c} hash {d:08X}, {}",
            since(e)
        ),
        7 => format!("input event class +{a:#X}, {}", since(b)),
        8 => format!("accept reached the menu, {}", since(a)),
        9 => format!(
            "focus {}: {b:#X} class +{c:#X} our label {d:08X}",
            if a == 1 { "gained" } else { "lost" }
        ),
        10 => format!("button id {a:08X} run, {}", since(b)),
        11 => format!(
            "tab {a:08X} label {b:08X} help {c:08X} template {d:08X}{}",
            if e == 1 { ", kept out" } else { "" }
        ),
        12 => format!(
            "tab {a:08X} built: {b} sections, {c} rows; pool in use {d} before, {e} after, of {f}"
        ),
        13 => {
            let name = match a {
                0 => "switch".to_owned(),
                gauge => format!("gauge (class {gauge})"),
            };
            let words = [c, d, e].map(|word| place(base, size, word)).join(" ");
            let float = f32::from_bits(f as u32);
            format!(
                "{name} reference in tab {b:08X}: {words}; value {f:08X} (integer {}, float {float})",
                f as i32
            )
        }
        14 => match b {
            0 => format!("text {a:08X} looked up: not a plain text"),
            words => format!("text {a:08X} looked up: {:?}", text_at(memory, words)),
        },
        15 => format!(
            "our row {a} {}",
            if b == 1 { "made" } else { "not made: no room" }
        ),
        other => format!("a record of kind {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::memory::Made;
    use super::*;

    const BASE: u64 = 0x1_4000_0000;
    const SIZE: u64 = 0xB00_0000;

    fn told(note: Note) -> String {
        let mut memory = Made::default();
        memory.put(0x9000, b"Settings\0");
        line(&memory, BASE, SIZE, &note.record())
    }

    #[test]
    fn a_note_reads_as_it_was_seen() {
        assert_eq!(
            told(Note::Open {
                screen: 0x7241_7E17,
                source: 0x01C4_6AD2,
                argument: 0xD174_B801,
                flag: 0,
                since: 12,
            }),
            "open screen 72417E17 from 01C46AD2 argument D174B801 flag 0, 12 ms after accept"
        );
        assert_eq!(
            told(Note::Accept { since: NEVER }),
            "accept reached the menu, no accept before"
        );
        assert_eq!(
            told(Note::TabBuilt {
                id: 0xB866_13FF,
                sections: 2,
                rows: 9,
                before: 14,
                after: 9,
                capacity: 80,
            }),
            "tab B86613FF built: 2 sections, 9 rows; pool in use 14 before, 9 after, of 80"
        );
    }

    #[test]
    fn a_reference_is_told_from_the_image_base() {
        let told = told(Note::Reference {
            gauge: 0,
            tab: 1,
            words: [BASE + 0x659_E6C0, 0, 0x2_0000_0000],
            value: 1,
        });
        assert!(told.contains("+0x659E6C0 0x0 0x200000000"), "{told}");
        assert!(told.contains("integer 1"), "{told}");
    }

    #[test]
    fn a_text_is_told_with_its_words() {
        let words = |words| told(Note::Text { hash: 7, words });
        assert_eq!(words(0x9000), "text 00000007 looked up: \"Settings\"");
        assert_eq!(words(0), "text 00000007 looked up: not a plain text");
    }

    #[test]
    fn a_full_record_keeps_every_word() {
        let words = std::array::from_fn(|index| index as u64 + 1);
        let told = told(Note::Raw {
            at: 0x5000,
            offset: 0x48,
            words,
        });
        assert!(told.starts_with("raw 0x5000+0x48: 0000000000000001 "));
        assert!(told.ends_with(" 0000000000000009"), "{told}");
        let built = Note::Built {
            at: 1,
            callers: [1, 2, 3, 4, 5, 6],
        };
        assert!(line(&Made::default(), BASE, SIZE, &built.record()).ends_with("+0x5 +0x6"));
    }
}
