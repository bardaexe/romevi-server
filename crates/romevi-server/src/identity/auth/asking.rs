// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who the arriving players are, asked of the portal by the server itself: their username, nickname
//! and picture ([`Proved`]). A join ticket proves only the account; nothing of the player's profile
//! comes through their PC.
//!
//! Players who arrive together share one request: the first of them waits [`GATHER`] for the others and
//! asks for all ([`Asker`]). The portal itself is behind a [`Source`] (`crate::portal::players`).

use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::names::Proved;
use super::{Auth, Refused, portal};
use crate::store::accounts::Profile;

/// What the launcher tells a player the server could not learn the names of.
const NO_NAMES: Refused = "portal-names";
/// The most accounts one request asks for (the portal takes no more).
pub(crate) const MOST_AT_ONCE: usize = 64;
/// How long the first to arrive waits for others to ask with.
const GATHER: Duration = Duration::from_millis(50);
/// How long a player waits for the portal's answer before the server goes by what it knows.
pub(crate) const PATIENCE: Duration = Duration::from_secs(5);
/// The names of the accounts found, by account id.
pub type Found = BTreeMap<String, Proved>;

/// Where the names come from: the portal, or a stand-in in tests.
pub trait Source: Send + Sync {
    /// The names of those of `accounts` (at most [`MOST_AT_ONCE`]) the portal knows here.
    fn names(&self, accounts: &[String]) -> Result<Found, String>;
}

/// What a player's place in a request came to, once it was answered.
type Place = Arc<Mutex<Option<Result<Option<Proved>, String>>>>;

/// Those who wait to be asked for.
#[derive(Default)]
struct Waiting {
    asked_for: Vec<(String, Place)>,
    /// One of them gathers the others now.
    gathering: bool,
}

/// The one who asks for everybody.
#[derive(Default)]
pub struct Asker {
    source: Mutex<Option<Arc<dyn Source>>>,
    waiting: Mutex<Waiting>,
    answered: Condvar,
}

fn open<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Asker {
    /// The names come from `source` from now on.
    pub fn ask_of(&self, source: Arc<dyn Source>) {
        *open(&self.source) = Some(source);
    }

    /// The names of `account`: none when the portal does not know it here. `Err` says why the portal
    /// did not answer in [`PATIENCE`].
    pub(crate) fn names(&self, account: &str) -> Result<Option<Proved>, String> {
        let source = open(&self.source)
            .clone()
            .ok_or("this server asks no portal")?;
        let until = Instant::now() + PATIENCE;
        let place = Place::default();
        let mut waiting = open(&self.waiting);
        waiting
            .asked_for
            .push((account.to_owned(), Arc::clone(&place)));
        loop {
            if let Some(answer) = open(&place).take() {
                return answer;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                waiting
                    .asked_for
                    .retain(|(_, other)| !Arc::ptr_eq(other, &place));
                return Err("the portal did not answer in time".to_owned());
            }
            let mine_waits = waiting
                .asked_for
                .iter()
                .any(|(_, other)| Arc::ptr_eq(other, &place));
            if mine_waits && !waiting.gathering {
                waiting.gathering = true;
                drop(waiting);
                self.ask_for_all(&source);
                waiting = open(&self.waiting);
                continue;
            }
            waiting = self
                .answered
                .wait_timeout(waiting, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Gathers those who arrive with the caller, asks `source` for them and answers each. Whoever
    /// arrives meanwhile, or did not fit, is asked for by one of theirs.
    fn ask_for_all(&self, source: &Arc<dyn Source>) {
        if open(&self.waiting).asked_for.len() < MOST_AT_ONCE {
            std::thread::sleep(GATHER);
        }
        let together: Vec<(String, Place)> = {
            let mut waiting = open(&self.waiting);
            waiting.gathering = false;
            let count = waiting.asked_for.len().min(MOST_AT_ONCE);
            waiting.asked_for.drain(..count).collect()
        };
        self.answered.notify_all();
        let mut accounts: Vec<String> = together.iter().map(|(id, _)| id.clone()).collect();
        accounts.sort_unstable();
        accounts.dedup();
        let found = source.names(&accounts);
        for (account, place) in together {
            let answer = found
                .as_ref()
                .map(|found| found.get(&account).cloned())
                .map_err(Clone::clone);
            *open(&place) = Some(answer);
        }
        // Under the lock, so nobody looks at their place and only then starts to wait.
        let _waiting = open(&self.waiting);
        self.answered.notify_all();
    }
}

impl Auth {
    /// Who `account` is, asked of the portal: their profile here, with the names it says. While it does
    /// not answer, those it said earlier; an account this server never heard of is refused then, and one
    /// the portal does not see on this server always. Nothing the player's PC says counts.
    pub(super) fn known(&self, account: &portal::Account, now: u64) -> Result<Profile, Refused> {
        let failed = |error: anyhow::Error| {
            error!("player", "could not keep a profile: {error:#}");
            "server"
        };
        let names = match self.asker.names(&account.id) {
            Ok(Some(names)) => {
                let kept = serde_json::to_string(&names).map_err(|_| "server")?;
                self.store.keep_names(&account.id, &kept).map_err(failed)?;
                Some(names)
            }
            Ok(None) => {
                info!(
                    "player",
                    "a sign-in was refused: the portal does not see it here"
                );
                return Err(NO_NAMES);
            }
            Err(why) => {
                warn!("player", "could not ask the portal who signs in: {why}");
                let kept = self.store.names_of(&account.id).map_err(failed)?;
                kept.and_then(|names| serde_json::from_str(&names).ok())
            }
        };
        let profile = match &names {
            Some(names) => self
                .store
                .sign_in(&account.id, names.display(), now)
                .map_err(failed)?,
            // Known from a sign-in before the names were kept.
            None => self
                .store
                .sign_in_again(&account.id, now)
                .map_err(failed)?
                .ok_or(NO_NAMES)?,
        };
        self.names.signed_in(account, names);
        Ok(profile)
    }
}

#[cfg(test)]
#[path = "asking_tests.rs"]
mod tests;
