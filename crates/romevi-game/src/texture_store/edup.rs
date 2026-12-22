// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Writing an alias table in the game's `EDUP` format: `EDUP`, the count (`u32`), then count
//! pairs of a texture key and the key it stands for (`u64` each).
//!
//! The loader (`0x1ACD830` of build 1.0.2.1) keeps the pairs as they are and the lookup searches
//! them by halves, so they are written sorted by key, each key once.

/// `EDUP`, the table's first four bytes.
pub const MAGIC: [u8; 4] = *b"EDUP";
/// The most pairs written: the loader builds its lookup's buckets for tables up to this many.
pub const MAX_PAIRS: usize = 0xFFFF;

/// Why a table was not written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EdupProblem {
    #[error("an alias table holds at most {MAX_PAIRS} names, not {0}")]
    TooMany(usize),
}

/// The table of `pairs` (`key`, `target`): sorted by key; of two pairs with one key, the first
/// given is kept.
pub fn write(pairs: &[(u64, u64)]) -> Result<Vec<u8>, EdupProblem> {
    let mut sorted: Vec<(u64, u64)> = pairs.to_vec();
    // A stable sort keeps the first given of a key first, and `dedup_by_key` keeps that one.
    sorted.sort_by_key(|&(key, _)| key);
    sorted.dedup_by_key(|&mut (key, _)| key);
    if sorted.len() > MAX_PAIRS {
        return Err(EdupProblem::TooMany(sorted.len()));
    }
    let mut out = Vec::with_capacity(8 + sorted.len() * 16);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&(sorted.len() as u32).to_le_bytes());
    for (key, target) in sorted {
        out.extend_from_slice(&key.to_le_bytes());
        out.extend_from_slice(&target.to_le_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs_of(table: &[u8]) -> Vec<(u64, u64)> {
        table[8..]
            .chunks(16)
            .map(|pair| {
                let word = |at: usize| u64::from_le_bytes(pair[at..at + 8].try_into().unwrap());
                (word(0), word(8))
            })
            .collect()
    }

    #[test]
    fn pairs_are_sorted_by_key_and_each_key_written_once() {
        let table = write(&[(30, 3), (10, 1), (20, 2), (10, 9)]).unwrap();
        assert_eq!(&table[..4], b"EDUP");
        assert_eq!(u32::from_le_bytes(table[4..8].try_into().unwrap()), 3);
        assert_eq!(table.len(), 8 + 3 * 16);
        assert_eq!(pairs_of(&table), [(10, 1), (20, 2), (30, 3)]);
    }

    #[test]
    fn keys_keep_every_bit() {
        let table = write(&[(u64::MAX, 0x8000_0000_0000_0001)]).unwrap();
        assert_eq!(pairs_of(&table), [(u64::MAX, 0x8000_0000_0000_0001)]);
    }

    #[test]
    fn an_empty_table_is_a_header() {
        assert_eq!(write(&[]).unwrap(), b"EDUP\0\0\0\0");
    }

    #[test]
    fn too_many_names_are_refused() {
        let pairs: Vec<(u64, u64)> = (0..=MAX_PAIRS as u64).map(|key| (key, key)).collect();
        assert_eq!(write(&pairs), Err(EdupProblem::TooMany(MAX_PAIRS + 1)));
    }
}
