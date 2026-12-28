// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The leases themselves: issued, renewed, bound to a game and ended.
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_session::{Error, PlayerId};

use super::seal::{hex, random};

/// How long a lease holds after it opened or was last renewed (the launcher pings every 2 s).
pub(crate) const LIFE: Duration = Duration::from_secs(8);
/// The most leases live at once: for every player the protocol carries, the one their game plays
/// with and the one of a start.
pub(crate) const MAX_LEASES: usize = 2 * romevi_session::PLAYER_CEILING;
/// What every lease token starts with (`JOIN` tells a lease from a ticket by it).
pub(crate) const TOKEN_FORM: &str = "l1.";
/// The random bytes of a lease token.
const TOKEN_SECRET_LEN: usize = 32;

pub(crate) struct Lease {
    /// The profile it was opened for; none for a launcher without a ticket.
    pub(crate) profile: Option<u64>,
    pub(crate) expires: Instant,
    /// The player its game joined as.
    pub(crate) bound: Option<PlayerId>,
    /// The account was banned since it opened.
    pub(crate) banned: bool,
    /// The mark of the server's mods its launcher has ready.
    pub(crate) mods: Option<String>,
}

impl Lease {
    /// A new lease for `profile`, not yet bound.
    fn new(profile: Option<u64>, expires: Instant) -> Self {
        Self {
            profile,
            expires,
            bound: None,
            banned: false,
            mods: None,
        }
    }

    fn live(&self, now: Instant) -> bool {
        !self.banned && self.expires > now
    }
}

#[cfg(test)]
thread_local! {
    /// How many leases this thread looked at ([`Registry::valid`]): the tests count what one
    /// sync costs with it.
    static LEASES_CHECKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many leases this thread looked at so far.
#[cfg(test)]
pub(crate) fn leases_checked() -> usize {
    LEASES_CHECKED.with(std::cell::Cell::get)
}

/// The leases, by token.
#[derive(Default)]
pub(crate) struct Registry(pub(crate) Mutex<BTreeMap<String, Lease>>);

impl Registry {
    /// A new lease for `profile`, live for [`LIFE`].
    pub(crate) fn issue(&self, profile: Option<u64>) -> Result<String, Error> {
        let mut leases = self.leases()?;
        let now = Instant::now();
        leases.retain(|_, lease| lease.expires > now);
        let room = leases.len() < MAX_LEASES;
        let token = room
            .then(random::<TOKEN_SECRET_LEN>)
            .transpose()?
            .map(|secret| format!("{TOKEN_FORM}{}", hex(&secret)))
            .ok_or(Error::Launcher)?;
        leases.insert(token.clone(), Lease::new(profile, now + LIFE));
        Ok(token)
    }

    /// The leases, locked (a poisoned lock refuses, as the launcher's own failure).
    pub(crate) fn leases(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, BTreeMap<String, Lease>>, Error> {
        self.0.lock().map_err(|_| Error::Launcher)
    }

    /// Whether the lease `token` is live and was opened for exactly `profile`.
    pub(crate) fn valid(&self, token: &str, profile: Option<u64>) -> bool {
        #[cfg(test)]
        LEASES_CHECKED.with(|count| count.set(count.get() + 1));
        self.0.lock().is_ok_and(|leases| {
            leases
                .get(token)
                .is_some_and(|lease| lease.live(Instant::now()) && lease.profile == profile)
        })
    }

    /// Whether the lease `token` is live, whoever it was opened for.
    pub(crate) fn live(&self, token: &str) -> bool {
        self.0.lock().is_ok_and(|leases| {
            leases
                .get(token)
                .is_some_and(|lease| lease.live(Instant::now()))
        })
    }

    /// The player the lease's game joined as, once it did.
    pub(crate) fn bound(&self, token: &str) -> Option<PlayerId> {
        self.0.lock().ok()?.get(token)?.bound
    }
    /// The lease's game joined as `id`: one game a lease.
    pub(crate) fn bind(&self, token: &str, id: PlayerId) -> Result<(), Error> {
        let mut leases = self.0.lock().map_err(|_| Error::Launcher)?;
        match leases.get_mut(token) {
            Some(lease) if lease.live(Instant::now()) && lease.bound.is_none() => {
                lease.bound = Some(id);
                Ok(())
            }
            _ => Err(Error::Launcher),
        }
    }

    /// The launcher of the lease has the mods of the set `mark` ready.
    pub(crate) fn mods_ready(&self, token: &str, mark: &str) -> Result<(), Error> {
        let mut leases = self.leases()?;
        let lease = leases.get_mut(token).ok_or(Error::Launcher)?;
        lease.mods = Some(mark.to_owned());
        Ok(())
    }

    /// The mark of the mods the lease's launcher has ready, if it said one.
    pub(crate) fn mods_of(&self, token: &str) -> Option<String> {
        self.0.lock().ok()?.get(token)?.mods.clone()
    }

    /// Renew the lease `token` for another [`LIFE`].
    pub(crate) fn ping(&self, token: &str) -> Result<(), Error> {
        let now = Instant::now();
        match self.leases()?.get_mut(token) {
            Some(lease) if lease.expires <= now => Err(Error::Launcher),
            Some(lease) if lease.banned => Err(Error::Banned),
            Some(lease) => {
                lease.expires = now + LIFE;
                Ok(())
            }
            None => Err(Error::Launcher),
        }
    }

    /// The account `profile` was banned: its leases end now, and their next ping hears why.
    pub(crate) fn revoke_profile(&self, profile: u64) {
        match self.0.lock() {
            Ok(mut leases) => leases
                .values_mut()
                .filter(|lease| lease.profile == Some(profile))
                .for_each(|lease| lease.banned = true),
            Err(error) => {
                warn!(
                    "admin",
                    "revoking a banned player's launcher session failed: {error}"
                );
            }
        }
    }
}

/// A lease stream's hold on its lease: dropped (the stream closed the lease, ended, failed or
/// was refused), the lease is gone at once.
pub(crate) struct Owner<'a> {
    pub(crate) registry: &'a Registry,
    pub(crate) token: String,
}

impl Drop for Owner<'_> {
    fn drop(&mut self) {
        match self.registry.0.lock() {
            Ok(mut leases) => {
                leases.remove(&self.token);
            }
            Err(error) => debug!("player", "cleaning up launcher sessions failed: {error}"),
        }
    }
}
