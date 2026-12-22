// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

fn word(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn count(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[8..12].try_into().unwrap())
}

#[test]
fn the_header_entries_and_keys_come_in_key_order() {
    let small = vec![0x11u8; 4096];
    let large = vec![0x22u8; 0x14000];
    let store = write(&[
        Texture {
            key: 0xB0,
            class: 0x0020_0000_1000_0FFF,
            bytes: &large,
        },
        Texture {
            key: 0xA0,
            class: 0x0120_0000_1000_0F0F,
            bytes: &small,
        },
    ])
    .unwrap();
    assert_eq!(&store[..8], [b'E', b'T', b'P', b'F', 0x7A, 0x02, 0, 0]);
    assert_eq!(count(&store), 2);
    assert_eq!(u32::from_le_bytes(store[12..16].try_into().unwrap()), 0);
    // Entries: the key 0xA0's first, both on 64 KiB boundaries after the table's block.
    assert_eq!(word(&store, 16), 0x0120_0000_1000_0F0F);
    assert_eq!(word(&store, 24), 16);
    assert_eq!(word(&store, 32), 0x0020_0000_1000_0FFF);
    assert_eq!(word(&store, 40), 32);
    assert_eq!(word(&store, 48), 0xA0);
    assert_eq!(word(&store, 56), 0xB0);
    assert!(store[64..16 * 4096].iter().all(|&byte| byte == 0));
    assert_eq!(&store[16 * 4096..17 * 4096], &small[..]);
    assert!(store[17 * 4096..32 * 4096].iter().all(|&byte| byte == 0));
    assert_eq!(&store[32 * 4096..32 * 4096 + large.len()], &large[..]);
    // The large one takes two blocks; the file ends on a block.
    assert_eq!(store.len(), 64 * 4096);
    assert_eq!(store.len() % 65536, 0);
}

#[test]
fn a_large_table_takes_the_blocks_it_needs() {
    // 3000 entries and keys take 72,016 bytes: two blocks before the first texture.
    const MANY: u64 = 3000;
    let textures: Vec<Texture<'_>> = (0..MANY)
        .map(|key| Texture {
            key,
            class: 1,
            bytes: &[],
        })
        .collect();
    let store = write(&textures).unwrap();
    assert_eq!(word(&store, 24), 32);
    assert_eq!(store.len(), 32 * 4096);
}

#[test]
fn too_many_none_or_twice_the_same_key_are_refused() {
    let bytes = [0u8; 16];
    let one = |key| Texture {
        key,
        class: 1,
        bytes: &bytes,
    };
    let many: Vec<Texture<'_>> = (0..=MAX_TEXTURES as u64).map(one).collect();
    assert_eq!(
        write(&many).unwrap_err(),
        EtpfProblem::TooMany(MAX_TEXTURES + 1)
    );
    assert_eq!(write(&[]).unwrap_err(), EtpfProblem::Empty);
    assert_eq!(write(&[one(7), one(7)]).unwrap_err(), EtpfProblem::Twice(7));
}
