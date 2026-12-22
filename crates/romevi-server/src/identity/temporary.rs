// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The profile of a player without an account on a development server (the `bot` command's
//! headless players): made at their join and gone with their seat, so resources spawn and know
//! them as anyone. Never signed in, never written to a store: no profile, no ban, no anti-cheat
//! flag is kept for one. A server with a license gives none.

use romevi_session::Error;

/// The top two bits of a temporary profile's id. A portal account's profile has the top bit set
/// (`crate::store::accounts::profile_id`), so no temporary one is ever an account's.
const MARK: u64 = 0b01;
/// How far the mark is shifted.
const MARK_SHIFT: u32 = u64::BITS - 2;

/// A new temporary profile.
pub(crate) fn profile() -> Result<u64, Error> {
    let mut random = [0u8; size_of::<u64>()];
    getrandom::fill(&mut random).map_err(|_| Error::Ticket)?;
    let below = u64::from_le_bytes(random) & ((1 << MARK_SHIFT) - 1);
    Ok(MARK << MARK_SHIFT | below)
}

/// Whether `profile` is a temporary one.
pub(crate) fn is(profile: u64) -> bool {
    profile >> MARK_SHIFT == MARK
}

/// `profile` when it is an account's: what may be written down about a player.
pub(crate) fn lasting(profile: Option<u64>) -> Option<u64> {
    profile.filter(|profile| !is(*profile))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_temporary_profile_is_new_each_time_and_never_an_account_s() {
        let (one, other) = (profile().unwrap(), profile().unwrap());
        assert_ne!(one, other);
        assert!(is(one) && is(other));
        assert_eq!(lasting(Some(one)), None);
        for account in ["account-1", "3f2a-77", ""] {
            let id = crate::store::accounts::profile_id(account);
            assert!(!is(id), "{account}");
            assert_eq!(lasting(Some(id)), Some(id));
        }
        assert_eq!(lasting(None), None);
    }
}
