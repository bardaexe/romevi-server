// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! No save is ever written: the game's two save requests answer "not now".
//!
//! `_REQUEST_AUTO_SAVE` (handler `+0x4460FB0`) calls its worker at [`AUTO_SAVE_CALL`]
//! (`+0x4481C60`), which answers 0 without doing anything while a load is pending (the byte
//! `+0x9DF77C0`) and otherwise asks the save manager (`+0x28BB740`). `_REQUEST_SCRIPT_SAVE`
//! (handler `+0x4461180`) calls its worker at [`SCRIPT_SAVE_CALL`] (`+0x44817F0`), which answers
//! 0 on the same byte and two other tests, otherwise `+0x28BB500`. Each call is replaced by one
//! that always answers 0, the game's own answer while a load is pending, so the game asks for
//! no save and writes none. Each call's five bytes are checked before it is replaced. The
//! development probe's counting hooks on the handlers' first bytes stay as they are.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::image::Image;

/// The auto save's call to its worker, the worker, and the call's bytes.
pub const AUTO_SAVE_CALL: u64 = 0x446_0FCE;
pub const AUTO_SAVE_WORKER: u64 = 0x448_1C60;
pub const AUTO_SAVE_BYTES: [u8; 5] = [0xE8, 0x8D, 0x0C, 0x02, 0x00];
/// The script save's call to its worker, the worker, and the call's bytes.
pub const SCRIPT_SAVE_CALL: u64 = 0x446_119E;
pub const SCRIPT_SAVE_WORKER: u64 = 0x448_17F0;
pub const SCRIPT_SAVE_BYTES: [u8; 5] = [0xE8, 0x4D, 0x06, 0x02, 0x00];

/// Both save requests are refused.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// Whether both of the game's save requests are refused ([`install`]): what this game changes in
/// its state then reaches no save.
pub fn refused() -> bool {
    REFUSED.load(Ordering::Acquire)
}

/// The answer of a save request that does nothing.
const NOT_NOW: u64 = 0;

/// What both calls reach instead of their worker.
extern "C" fn no_save() -> u64 {
    NOT_NOW
}

/// What came of one replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replaced {
    In,
    /// The call's bytes are not this build's.
    NotThisBuild,
    /// The runtime refused, with its code.
    Refused(i32),
}

/// Replace both calls. Only while the runtime is attaching the framework; once. What came of
/// each, by its native's name.
pub fn install(image: &Image) -> [(&'static str, Replaced); 2] {
    let host = image.host();
    let replaced = [
        (
            "_REQUEST_AUTO_SAVE",
            AUTO_SAVE_CALL,
            AUTO_SAVE_WORKER,
            AUTO_SAVE_BYTES,
        ),
        (
            "_REQUEST_SCRIPT_SAVE",
            SCRIPT_SAVE_CALL,
            SCRIPT_SAVE_WORKER,
            SCRIPT_SAVE_BYTES,
        ),
    ]
    .map(|(native, call, worker, bytes)| {
        if image.read::<5>(image.at(call)) != Some(bytes) {
            return (native, Replaced::NotThisBuild);
        }
        // SAFETY: the runtime checks the call at the site goes to the worker; the replacement
        // takes nothing the worker took and gives the answer it gives while a load is pending.
        let code = unsafe {
            (host.replace)(
                image.at(call),
                image.at(worker),
                no_save as *const () as u64,
            )
        };
        (
            native,
            if code == 0 {
                Replaced::In
            } else {
                Replaced::Refused(code)
            },
        )
    });
    let refused = replaced.iter().all(|(_, one)| *one == Replaced::In);
    REFUSED.store(refused, Ordering::Release);
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_call_reaches_its_worker() {
        for (call, worker, bytes) in [
            (AUTO_SAVE_CALL, AUTO_SAVE_WORKER, AUTO_SAVE_BYTES),
            (SCRIPT_SAVE_CALL, SCRIPT_SAVE_WORKER, SCRIPT_SAVE_BYTES),
        ] {
            assert_eq!(bytes[0], 0xE8);
            let displacement = i32::from_le_bytes(bytes[1..].try_into().unwrap());
            assert_eq!(
                call.wrapping_add(5)
                    .wrapping_add_signed(i64::from(displacement)),
                worker
            );
            assert!(call > 0x1000 && worker + 8 <= crate::image::MIN_IMAGE_SIZE);
        }
    }

    #[test]
    fn a_save_request_is_answered_not_now() {
        assert_eq!(no_save(), 0);
    }
}
