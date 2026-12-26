// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which arguments a native's handler reads as a whole number and nothing else, such as a bone, a count
//! or a hash (`data/plain-numbers.tsv`, written by `tools/natives/plain_numbers.py` from the handlers'
//! own code). Such a number is taken whatever it is ([`Call::numbers`](crate::Call::numbers)).
//!
//! The list alone decides, never how a row of the natives table is labelled or typed: a new or a
//! changed row is in it only once the tool has read its handler. It holds for the one executable it was
//! read from ([`build`]) and, in it, for the handler each entry names; everywhere else an argument is
//! treated as if there were no list.

use super::kinds::Native;
use std::collections::HashMap;

pub(super) static SOURCE: &str = include_str!("../data/plain-numbers.tsv");

/// The line that names the executable.
const BUILD: &str = "build\t";

/// The BLAKE3 of the game's executable the list was read from, in hexadecimal.
pub fn build() -> &'static str {
    SOURCE
        .lines()
        .find_map(|line| line.strip_prefix(BUILD))
        .unwrap_or_default()
}

/// One entry: the native's id, its handler's offset and its cells, all hexadecimal.
pub(super) fn read_line(line: &str) -> Option<(u64, (u64, u64))> {
    let mut fields = line
        .split('\t')
        .map(|field| u64::from_str_radix(field, 16).ok());
    Some((fields.next()??, (fields.next()??, fields.next()??)))
}

/// Marks the cells `source` lists on `natives`: on those a resource may call, whose handler is the one
/// that was read. How many natives were marked.
pub(super) fn mark(natives: &mut [Native], source: &str) -> usize {
    let listed: HashMap<u64, (u64, u64)> = source.lines().filter_map(read_line).collect();
    let mut marked = 0;
    for native in natives {
        if let Some((offset, cells)) = listed.get(&native.hash)
            && *offset == native.offset
            && native.refusal().is_none()
        {
            native.plain_cells = *cells;
            marked += 1;
        }
    }
    marked
}
