// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's pool handles held to the game's pools before the call.
//!
//! The game finds a volume, an item set, a script instance, an interior or a localized text by
//! its handle's slot and never compares the slot with its pool's capacity
//! ([`romevi_natives::pools`]). So each handle a call carries is checked here against the pool
//! read from the game's memory ([`romevi_game::script_pools`]): a slot past the end is refused,
//! and where the native itself checks nothing, a handle that names no live object too. A pool
//! that cannot be read, or does not look as this build makes it, refuses the call: the game
//! would read through the same pointer.

use std::sync::atomic::{AtomicBool, Ordering};

use romevi_game::hooks::decode::Memory;
use romevi_game::hooks::sites::script_pools as sites;
use romevi_game::script_pools::{script_pool, word};
use romevi_natives::{Call, NotAHandle, Pool, PoolHandle, admit};

/// Whether each pool's capacity was logged yet, in [`Pool::ALL`]'s order.
static LOGGED: [AtomicBool; Pool::ALL.len()] = [const { AtomicBool::new(false) }; Pool::ALL.len()];

/// Where the pool's pointer is (from the image base), and its slot size.
fn site(pool: Pool) -> (u64, u32) {
    match pool {
        Pool::Handles => (sites::HANDLES, sites::HANDLES_SLOT),
        Pool::Instances => (sites::INSTANCES, sites::INSTANCES_SLOT),
        Pool::Interiors => (sites::INTERIORS, sites::INTERIORS_SLOT),
        Pool::Texts => (sites::TEXTS, sites::TEXTS_SLOT),
    }
}

/// One object of the pool, for a message.
fn one(pool: Pool) -> &'static str {
    match pool {
        Pool::Handles => "handle",
        Pool::Instances => "instance",
        Pool::Interiors => "interior",
        Pool::Texts => "text",
    }
}

/// Check every pool handle `call` hands `native` against the pools in `memory` (the image based
/// at `base`). The error names the native, the argument, `resource`, the value and the pool.
pub(super) fn check(
    memory: &impl Memory,
    base: u64,
    resource: &str,
    native: &romevi_natives::Native,
    call: &Call,
) -> Result<(), String> {
    for (index, entry, handle) in call.pool_handles() {
        if entry.pool.takes_none() && romevi_natives::pools::none(handle) {
            continue;
        }
        let refused = |why: String| refusal(resource, native, index, entry, &why);
        let (offset, slot_size) = site(entry.pool);
        let pool = script_pool(memory, base + offset, slot_size).map_err(|why| {
            refused(format!(
                "the game's {} pool could not be read ({why})",
                entry.pool.name()
            ))
        })?;
        if !LOGGED[entry.pool as usize].swap(true, Ordering::Relaxed) {
            tracing::info!(
                "the game's {} pool has {} slots",
                entry.pool.name(),
                pool.capacity
            );
        }
        admit(handle, entry, pool.capacity, pool.live, |slot| {
            word(memory, &pool, slot)
        })
        .map_err(|not| {
            refused(match not {
                NotAHandle::PastTheEnd { slot, capacity } => format!(
                    "{handle} is not a handle the game gave (slot {slot} of its {}, which have \
                     {capacity})",
                    entry.pool.name()
                ),
                NotAHandle::NotLive { .. } => {
                    format!("{handle} names no live {}", one(entry.pool))
                }
            })
        })?;
    }
    Ok(())
}

fn refusal(
    resource: &str,
    native: &romevi_natives::Native,
    index: usize,
    entry: &PoolHandle,
    why: &str,
) -> String {
    let parameter = &native.parameters[index];
    let field = entry
        .offset
        .map(|offset| format!(", its field at {offset:#x}"))
        .unwrap_or_default();
    format!(
        "{}: argument {} (`{} {}`{field}) from {resource} is refused: {why}",
        native.name,
        index + 1,
        parameter.written,
        parameter.name
    )
}

#[cfg(test)]
mod tests {
    use super::super::execute::{Failed, execute_in};
    use super::*;
    use romevi_natives::{SCRATCH_BYTES, Scratch};
    use serde_json::{Value, json};

    /// The game's memory as byte blocks at chosen addresses, the image based at 0.
    #[derive(Default)]
    struct Blocks(Vec<(u64, Vec<u8>)>);

    impl Memory for Blocks {
        fn read_into(&self, address: u64, out: &mut [u8]) -> bool {
            self.0.iter().any(|(base, data)| {
                let at = address.wrapping_sub(*base) as usize;
                let fits = address >= *base && at + out.len() <= data.len();
                if fits {
                    out.copy_from_slice(&data[at..at + out.len()]);
                }
                fits
            })
        }
    }

    /// Memory nothing may read: a native with no pool entry never asks.
    struct Untouched;

    impl Memory for Untouched {
        fn read_into(&self, address: u64, _: &mut [u8]) -> bool {
            panic!("{address:#x} was read")
        }
    }

    const HEADER: u64 = 0x2_0000;
    const WORDS: u64 = 0x3_0000;
    const INTERIORS: u32 = 256;

    /// An interiors pool of 256 slots, every word zero.
    fn interiors() -> Blocks {
        let mut header = vec![0u8; 0x38];
        header[0x08..0x0C].copy_from_slice(&sites::INTERIORS_SLOT.to_le_bytes());
        header[0x0C..0x10].copy_from_slice(&INTERIORS.to_le_bytes());
        header[0x28..0x30].copy_from_slice(&WORDS.to_le_bytes());
        header[0x30..0x34].copy_from_slice(&0xFF_FFFFu32.to_le_bytes());
        Blocks(vec![
            (sites::INTERIORS, HEADER.to_le_bytes().to_vec()),
            (HEADER, header),
            (WORDS, vec![0; INTERIORS as usize * 4]),
        ])
    }

    fn called(
        memory: &impl Memory,
        scratch: &mut Scratch,
        name: &str,
        args: Vec<Value>,
    ) -> Result<bool, Failed> {
        let native = romevi_natives::table().find(name).unwrap();
        let mut ran = false;
        execute_in(
            scratch,
            "hud",
            native,
            &args,
            |call| check(memory, 0, "hud", native, call),
            |_| {
                ran = true;
                Ok(())
            },
        )?;
        Ok(ran)
    }

    #[test]
    fn a_handle_past_its_pool_is_refused_before_the_game_is_called() {
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        let memory = interiors();
        for (handle, slot) in [
            (-1i64, 16_777_215u32),
            (i64::from(INTERIORS) << 8, INTERIORS),
        ] {
            match called(
                &memory,
                &mut scratch,
                "SET_INTERIOR_ACTIVE",
                vec![json!(handle), json!(0)],
            ) {
                Err(Failed::Refused(error)) => assert_eq!(
                    error,
                    format!(
                        "SET_INTERIOR_ACTIVE: argument 1 (`int interior`) from hud is refused: \
                         {} is not a handle the game gave (slot {slot} of its interiors, which \
                         have 256)",
                        handle as u32
                    )
                ),
                other => panic!("{other:?}"),
            }
            assert_eq!(scratch.used(), 0);
        }
        // Inside the pool, live or not: the game decides.
        let last = (i64::from(INTERIORS) - 1) << 8 | 3;
        for handle in [0, last] {
            assert!(
                called(
                    &memory,
                    &mut scratch,
                    "SET_INTERIOR_ACTIVE",
                    vec![json!(handle), json!(0)]
                )
                .unwrap()
            );
        }
        assert_eq!(scratch.used(), 0);
    }

    #[test]
    fn a_pool_that_cannot_be_read_refuses_the_call() {
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        match called(
            &Blocks::default(),
            &mut scratch,
            "SET_INTERIOR_ACTIVE",
            vec![json!(0x100), json!(0)],
        ) {
            Err(Failed::Refused(error)) => assert!(
                error.contains("from hud is refused: the game's interiors pool could not be read"),
                "{error}"
            ),
            other => panic!("{other:?}"),
        }
        assert_eq!(scratch.used(), 0);
    }

    #[test]
    fn none_in_the_shared_pool_and_natives_without_handles_never_read_a_pool() {
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        for handle in [0, -1] {
            assert!(
                called(
                    &Untouched,
                    &mut scratch,
                    "DOES_VOLUME_EXIST",
                    vec![json!(handle)]
                )
                .unwrap()
            );
        }
        assert!(
            called(
                &Untouched,
                &mut scratch,
                "SET_ENTITY_HEALTH",
                vec![
                    json!(null),
                    json!(100),
                    json!(null),
                    json!(false),
                    json!(false)
                ],
            )
            .unwrap()
        );
    }
}
