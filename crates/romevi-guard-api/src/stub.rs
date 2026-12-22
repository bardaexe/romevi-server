// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! The library's place when there is none: the same functions, which take everything and never
//! say anything. A server on it runs without anti-cheat detection and says so ([`NOTICE`]).

use crate::INTERFACE_VERSION;
use crate::library::{Functions, Library, OK};

/// What a server without the library tells its owner.
pub const NOTICE: &str =
    "This server runs without anti-cheat detection: only the server's own rules apply.";

/// The stub's functions.
pub const FUNCTIONS: Functions = Functions {
    version,
    init: take,
    feed: take,
    poll,
    shutdown,
};

extern "C" fn version() -> u32 {
    INTERFACE_VERSION
}

unsafe extern "C" fn take(_: *const u8, _: usize) -> i32 {
    OK
}

/// Nothing to say: a record of no bytes.
unsafe extern "C" fn poll(_: *mut u8, _: usize) -> i32 {
    0
}

extern "C" fn shutdown() {}

/// The stub, started.
pub fn library() -> Library {
    // SAFETY: the functions above read no pointer, keep nothing and are always callable.
    unsafe { Library::start(FUNCTIONS, &[]) }.expect("the stub speaks its own crate's version")
}

#[cfg(test)]
mod tests {
    use crate::Observation;

    #[test]
    fn the_stub_takes_everything_and_says_nothing() {
        let mut library = super::library();
        for kind in 0..3 {
            let observation = Observation {
                kind,
                at: 1,
                player: 2,
                body: vec![0; 8],
            };
            assert_eq!(library.feed(&observation), Ok(()));
            assert_eq!(library.poll(), Ok(None));
        }
    }
}
