// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Session tokens: the secret a member shows (`RESUME <version> <token>`) to take its seat back
//! after its connection dropped. Player ids are sequential and public, so only this proves who
//! resumes. A token is never logged.

use romevi_session::Error;

/// Bytes of randomness in a token (128 bits).
const BYTES: usize = 16;

/// A new token: 128 bits from the operating system, as 32 lowercase hex digits.
pub(crate) fn issue() -> String {
    let mut bytes = [0u8; BYTES];
    // A token nobody can guess or none at all: never a fallback value.
    getrandom::fill(&mut bytes).expect("the operating system's random source failed");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `value` has the shape of a token (it comes back exactly as it was issued).
pub(crate) fn validate(value: &str) -> Result<(), Error> {
    let shaped = value.len() == 2 * BYTES
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if shaped { Ok(()) } else { Err(Error::BadFrame) }
}

/// Whether `supplied` is `expected`, byte for byte. For equal lengths the time taken does not
/// depend on where, or whether, they differ: every byte is looked at. (A length is no secret.)
pub(crate) fn key_matches(expected: &str, supplied: &str) -> bool {
    let (expected, supplied) = (expected.as_bytes(), supplied.as_bytes());
    if expected.len() != supplied.len() {
        return false;
    }
    let differences = expected
        .iter()
        .zip(supplied)
        .fold(0u8, |seen, (a, b)| seen | (a ^ b));
    std::hint::black_box(differences) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_well_formed_and_differ() {
        let (first, second) = (issue(), issue());
        assert!(validate(&first).is_ok());
        assert!(validate(&second).is_ok());
        assert_ne!(first, second);
        assert_ne!(first[..16], first[16..]);
    }

    #[test]
    fn only_32_lowercase_hex_digits_are_a_token() {
        let good = "0123456789abcdef0123456789abcdef";
        assert!(validate(good).is_ok());
        for bad in [
            good[..31].to_owned(),
            format!("{good}0"),
            good.replace("abcdef", "ABCDEF"),
            good.replace('f', "g"),
        ] {
            assert!(matches!(validate(&bad), Err(Error::BadFrame)), "{bad}");
        }
    }
}
