// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Session tokens: the secret a member uses to take its seat back after its
//! connection drops (`RESUME 5 <token>`).
//!
//! Player IDs are sequential and public (every `STATE` lists them), so they
//! cannot prove who is resuming. A token is 128 bits that only the server
//! and that member know; it is compared in constant time like the keys,
//! replaced on every resume, and never logged.

use romevi_session::Error;
use std::{
    fmt::Write as _,
    hash::{BuildHasher, Hasher, RandomState},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static ISSUED: AtomicU64 = AtomicU64::new(0);

/// 32 lowercase hexadecimal digits.
///
/// shortcut: the randomness is the standard library's `RandomState`, whose
/// SipHash keys come from the operating system's random source once per
/// thread. Hashing a counter under those secret keys gives values nobody
/// without the keys can predict, without a new dependency. A crate such as
/// `getrandom` is the plain choice once the server has its own repository.
pub(crate) fn issue() -> String {
    let issued = ISSUED.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    let mut token = String::with_capacity(32);
    for half in 0..2_u8 {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(issued);
        hasher.write_u128(nanos);
        hasher.write_u8(half);
        let _ = write!(token, "{:016x}", hasher.finish());
    }
    token
}

/// Whether `value` has the shape `issue` gives a token. The client treats a
/// token as an opaque word and sends it back as it was received.
pub(crate) fn validate(value: &str) -> Result<(), Error> {
    if value.len() == 32
        && value
            .bytes()
            .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
    {
        Ok(())
    } else {
        Err(Error::BadFrame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_well_formed_and_differ() {
        let first = issue();
        let second = issue();
        validate(&first).expect("32 hex digits");
        validate(&second).expect("32 hex digits");
        assert_ne!(first, second);
        assert_ne!(first[..16], first[16..]);
    }
}
