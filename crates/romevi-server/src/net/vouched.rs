// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Connections counted by their player's profile instead of their address. Once a connection
//! has shown a valid sign-in ticket (a launcher's lease opened for a profile, a seat joined or
//! resumed with one), the transport stops counting it toward its address's limit
//! (`players.connections_per_address`), so any number of signed-in players can share one address (a
//! mobile carrier, a campus, a proxy). It counts toward its profile instead: at most
//! [`PROFILE_CONNECTIONS`] at once, so one account cannot open connections without end. Past
//! that, a connection stays counted by its address. Guests are always counted by address.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// Connections one profile may hold counted by its profile: its game and its launcher, and one
/// of each reconnecting.
pub(crate) const PROFILE_CONNECTIONS: usize = 4;

/// The connections each profile holds counted by it.
#[derive(Default)]
pub(crate) struct Vouched(Arc<Mutex<HashMap<u64, usize>>>);

/// One connection counted by `profile` for as long as this lives.
pub(crate) struct Vouch {
    counts: Arc<Mutex<HashMap<u64, usize>>>,
    profile: u64,
}

impl Vouched {
    /// One connection more for `profile`, unless it holds [`PROFILE_CONNECTIONS`] already.
    pub(crate) fn take(&self, profile: u64) -> Option<Vouch> {
        let mut counts = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let held = counts.entry(profile).or_default();
        if *held >= PROFILE_CONNECTIONS {
            return None;
        }
        *held += 1;
        Some(Vouch {
            counts: Arc::clone(&self.0),
            profile,
        })
    }

    /// The connections `profile` holds counted by it now.
    #[cfg(test)]
    pub(crate) fn held(&self, profile: u64) -> usize {
        let counts = self.0.lock().unwrap_or_else(|e| e.into_inner());
        counts.get(&profile).copied().unwrap_or(0)
    }
}

impl Drop for Vouch {
    fn drop(&mut self) {
        let mut counts = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(held) = counts.get_mut(&self.profile) {
            *held = held.saturating_sub(1);
            if *held == 0 {
                counts.remove(&self.profile);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_holds_a_few_connections_at_most() {
        let vouched = Vouched::default();
        let mut held: Vec<Vouch> = (0..PROFILE_CONNECTIONS)
            .map(|_| vouched.take(7).expect("room"))
            .collect();
        assert!(vouched.take(7).is_none());
        assert!(vouched.take(8).is_some(), "another profile has its own");
        held.pop();
        assert_eq!(vouched.held(7), PROFILE_CONNECTIONS - 1);
        assert!(vouched.take(7).is_some());
    }

    #[test]
    fn the_count_goes_when_the_last_connection_does() {
        let vouched = Vouched::default();
        drop(vouched.take(7));
        assert_eq!(vouched.held(7), 0);
        assert!(vouched.0.lock().unwrap().is_empty());
    }
}
