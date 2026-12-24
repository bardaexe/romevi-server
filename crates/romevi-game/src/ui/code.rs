// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A function of the title that the framework calls directly, and the bytes it must start with.
//! Nothing is called before its bytes matched: the build never changes, but a function that does
//! not start as read means the image is not the one these offsets were taken from, and then the
//! feature that needs it reports itself unsupported instead (`docs/design/GAME-UI.md`).
//!
//! The pattern form (`"48 8B 05 ?? ?? ?? ?? C3"`, `??` any byte) and the check of each fixed run
//! are ported from SixM (`mods/sixm/src/game_notice.rs`: `Code`, `runs`, `holds`;
//! GPL-3.0-or-later). The addresses come from VISE (github.com/letilav0/VISE, Copyright (c) 2026 letilav0, MIT)
//! and vise-skate (github.com/xdyujx/vise-skate, Copyright (c) 2026 xdyujx, MIT), as SixM carries
//! them; the root `NOTICE.md` holds both notices.

use std::collections::BTreeSet;
use std::sync::Mutex;

use crate::image::Image;

/// A function of the title: a name for the log, its offset from the image base, and the bytes it
/// starts with (hex pairs, `??` for any byte).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Code {
    pub name: &'static str,
    pub rva: u64,
    pub bytes: &'static str,
}

/// The pattern's fixed runs: `(offset, bytes)`. A token that is not a hex pair or `??` makes it
/// empty, and an empty pattern never matches.
pub fn runs(pattern: &str) -> Vec<(usize, Vec<u8>)> {
    let mut out: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut open = false;
    for (index, token) in pattern.split_whitespace().enumerate() {
        if token == "??" {
            open = false;
            continue;
        }
        let Ok(byte) = u8::from_str_radix(token, 16) else {
            return Vec::new();
        };
        if token.len() != 2 {
            return Vec::new();
        }
        match out.last_mut() {
            Some((_, run)) if open => run.push(byte),
            _ => out.push((index, vec![byte])),
        }
        open = true;
    }
    out
}

/// How many bytes the pattern covers.
pub fn length(pattern: &str) -> usize {
    pattern.split_whitespace().count()
}

/// Whether `code` starts as its pattern says, reading through `read(rva, out)` (false when the
/// bytes cannot be read).
pub fn matches(code: &Code, read: impl Fn(u64, &mut [u8]) -> bool) -> bool {
    let runs = runs(code.bytes);
    !runs.is_empty()
        && runs.iter().all(|(offset, bytes)| {
            let mut found = vec![0u8; bytes.len()];
            read(code.rva + *offset as u64, &mut found) && found == *bytes
        })
}

/// The functions a game runtime may put its own in place of while ours goes on: this framework only calls
/// them, so whichever runs is right (larp-more-better has a quicker lock).
const ONLY_CALLED: [u64; 2] = [super::LOCK.rva, super::UNLOCK.rva];
/// `jmp rel32`, and what a runtime fills the rest of the bytes it moved with.
const NEAR_JUMP: u8 = 0xE9;
const NEAR_JUMP_LEN: usize = 5;
const FILLERS: [u8; 2] = [0xCC, 0x90];
/// How many of the function's own bytes must still follow the jump.
const LEAST_LEFT: usize = 3;

/// Whether `code` begins with a jump another put there and goes on with its own bytes: where the jump
/// leads, from the image base.
fn relayed(code: &Code, read: impl Fn(u64, &mut [u8]) -> bool) -> Option<i64> {
    let mut found = vec![0u8; length(code.bytes)];
    if !read(code.rva, &mut found) || *found.first()? != NEAR_JUMP {
        return None;
    }
    let distance = i32::from_le_bytes(found.get(1..NEAR_JUMP_LEN)?.try_into().ok()?);
    let left = NEAR_JUMP_LEN
        + found[NEAR_JUMP_LEN..]
            .iter()
            .take_while(|byte| FILLERS.contains(byte))
            .count();
    let own = runs(code.bytes).into_iter().flat_map(|(at, bytes)| {
        let place = move |(index, byte)| (at + index, byte);
        bytes.into_iter().enumerate().map(place)
    });
    let own: Vec<(usize, u8)> = own.filter(|(at, _)| *at >= left).collect();
    let kept = own.len() >= LEAST_LEFT && own.iter().all(|(at, byte)| found[*at] == *byte);
    kept.then(|| code.rva as i64 + NEAR_JUMP_LEN as i64 + i64::from(distance))
}

/// Whether `code`, which is [`ONLY_CALLED`], runs a game runtime's function in its place.
fn runs_the_runtimes(image: &Image, code: &Code) -> bool {
    ONLY_CALLED.contains(&code.rva)
        && relayed(code, |rva, out| image.read_into(image.at(rva), out)).is_some_and(|to| {
            let to = image.base.wrapping_add_signed(to);
            let outside = !(image.base..image.base + image.size).contains(&to);
            outside && crate::callhook::is_code(to as usize)
        })
}

/// The functions already logged, matched or not: each is written to `framework.log` once.
static LOGGED: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

/// Whether `code` holds in the running game, read through the runtime's guarded read. The first
/// answer for each function is written to the log.
pub fn holds(image: &Image, code: &Code) -> bool {
    let own = matches(code, |rva, out| image.read_into(image.at(rva), out));
    let held = own || runs_the_runtimes(image, code);
    let first = LOGGED
        .lock()
        .map(|mut logged| logged.insert(code.name))
        .unwrap_or(false);
    if first {
        if held && !own {
            tracing::info!(
                "ui: {} at +{:#X} is the game runtime's own, and is called as it is",
                code.name,
                code.rva
            );
        } else if held {
            tracing::info!("ui: {} at +{:#X} matched its bytes", code.name, code.rva);
        } else {
            tracing::warn!(
                "ui: {} at +{:#X} does not start with the bytes it should; what needs it is unsupported in this game",
                code.name,
                code.rva
            );
        }
    }
    held
}

/// Whether every one of `codes` holds.
pub fn all_hold(image: &Image, codes: &[&Code]) -> bool {
    // Each is checked (and logged), not only up to the first that fails.
    let held: Vec<bool> = codes.iter().map(|code| holds(image, code)).collect();
    held.into_iter().all(|held| held)
}

/// The first call of a function, written to the log once.
pub fn first_use(code: &Code) {
    static USED: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    if USED
        .lock()
        .map(|mut used| used.insert(code.name))
        .unwrap_or(false)
    {
        tracing::info!("ui: first call of {} (+{:#X})", code.name, code.rva);
    }
}

/// Bytes of a PE file at an image offset (`rva`), for checking the image file itself: none when
/// the file is not a PE or the range is outside its sections.
pub fn file_bytes(file: &[u8], rva: u64, length: usize) -> Option<&[u8]> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(file.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?));
    let header = u32_at(0x3C)? as usize;
    if file.get(header..header + 4)? != b"PE\0\0" {
        return None;
    }
    let sections = usize::from(u16_at(header + 6)?);
    let optional = usize::from(u16_at(header + 20)?);
    let first = header + 24 + optional;
    for section in 0..sections {
        let at = first + section * 40;
        let virtual_size = u64::from(u32_at(at + 8)?);
        let virtual_address = u64::from(u32_at(at + 12)?);
        let raw_size = u64::from(u32_at(at + 16)?);
        let raw_pointer = u64::from(u32_at(at + 20)?);
        let span = virtual_size.max(raw_size);
        if rva >= virtual_address && rva + length as u64 <= virtual_address + span {
            let start = usize::try_from(raw_pointer + rva - virtual_address).ok()?;
            return file.get(start..start + length);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_is_its_fixed_runs() {
        assert_eq!(
            runs("48 8B 05 ?? ?? ?? ?? C3"),
            vec![(0, vec![0x48, 0x8B, 0x05]), (7, vec![0xC3])]
        );
        assert_eq!(
            runs("BA 10 00 00 00 E9"),
            vec![(0, vec![0xBA, 0x10, 0, 0, 0, 0xE9])]
        );
        assert!(runs("zz").is_empty());
        assert!(runs("123").is_empty());
        assert!(runs("?? ??").is_empty());
        assert_eq!(length("48 ?? C3"), 3);
    }

    #[test]
    fn a_code_matches_only_its_own_bytes() {
        let memory = [0x48u8, 0x8B, 0x05, 0x11, 0x22, 0x33, 0x44, 0xC3];
        let read = |rva: u64, out: &mut [u8]| {
            let start = rva as usize;
            match memory.get(start..start + out.len()) {
                Some(bytes) => {
                    out.copy_from_slice(bytes);
                    true
                }
                None => false,
            }
        };
        let code = Code {
            name: "test",
            rva: 0,
            bytes: "48 8B 05 ?? ?? ?? ?? C3",
        };
        assert!(matches(&code, read));
        assert!(!matches(
            &Code {
                bytes: "48 8B 05 ?? ?? ?? ?? C4",
                ..code
            },
            read
        ));
        // Past what can be read: no match.
        assert!(!matches(&Code { rva: 4, ..code }, read));
    }

    #[test]
    fn a_function_a_runtime_replaced_is_known_by_the_jump_and_its_own_bytes_after_it() {
        let lock = &super::super::LOCK;
        // As larp-more-better leaves it: twelve bytes moved, then the function's own.
        let mut memory = vec![0u8; lock.rva as usize];
        memory.extend([NEAR_JUMP, 0xFB, 0xFF, 0x0F, 0x00]);
        memory.extend([0xCC; 7]);
        memory.extend([0x8B, 0x69, 0x1C, 0x48]);
        let asked = |memory: &[u8]| {
            relayed(lock, |rva, out| {
                let at = rva as usize;
                let bytes = memory.get(at..at + out.len());
                bytes.map(|bytes| out.copy_from_slice(bytes)).is_some()
            })
        };
        assert_eq!(asked(&memory), Some(lock.rva as i64 + 0x10_0000));
        let own_byte = memory.len() - 1;
        memory[own_byte] ^= 1;
        assert_eq!(asked(&memory), None, "other code follows");
        memory[own_byte] ^= 1;
        memory[lock.rva as usize] = 0xE8;
        assert_eq!(asked(&memory), None, "no jump");
    }

    #[test]
    fn file_bytes_follow_the_section_table() {
        // A PE header at 0x40 with one section: image offset 0x1000 is file offset 0x200.
        let mut file = vec![0u8; 0x400];
        file[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        file[0x40..0x44].copy_from_slice(b"PE\0\0");
        file[0x46..0x48].copy_from_slice(&1u16.to_le_bytes());
        file[0x54..0x56].copy_from_slice(&0u16.to_le_bytes());
        let section = 0x40 + 24;
        file[section + 8..section + 12].copy_from_slice(&0x100u32.to_le_bytes());
        file[section + 12..section + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        file[section + 16..section + 20].copy_from_slice(&0x100u32.to_le_bytes());
        file[section + 20..section + 24].copy_from_slice(&0x200u32.to_le_bytes());
        file[0x210] = 0xAB;
        assert_eq!(file_bytes(&file, 0x1010, 1), Some(&[0xAB][..]));
        assert_eq!(file_bytes(&file, 0x2000, 1), None);
        assert_eq!(file_bytes(b"MZ", 0, 1), None);
    }
}
