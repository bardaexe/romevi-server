// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a server asks of a player's PC before it lets them in, and who meets it. The portal signs
//! into the join ticket how the PC was proven (`guard`), its system (`platform`), and, for a PC
//! that is in order and cannot prove it, until when it is let in all the same (`guard_pass`).
//!
//! This server asks for nothing yet ([`ASKED`]): everyone comes in, whatever their ticket says.

use std::collections::BTreeMap;
use std::sync::{Mutex, RwLock};
use std::time::Duration;

use serde_json::Value;

use super::portal::Account;

/// What this server asks for: nothing. It is no setting: once ROME VI asks, every server does.
const ASKED: Option<Level> = None;

/// What a server asks of a PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code, reason = "asked for once PCs can be proven everywhere")]
pub(crate) enum Level {
    /// A proven PC, one in a known cloud among them.
    Standard,
    /// A proven PC that is no virtual one.
    Strict,
}

impl Level {
    /// The word the portal and the console know it by.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Strict => "strict",
        }
    }
}

/// What the server asks for, and what it knows of itself for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Asks {
    level: Option<Level>,
    /// The owner lets players on Linux in, whose PCs cannot be proven. Off unless they say so:
    /// the setting `anticheat_allow_linux`, listed once a level is asked.
    linux: bool,
    /// This server's portal id, which a test ticket has to name.
    server: Option<String>,
}

/// How a PC was proven.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Proven {
    /// The ticket does not say, or says something this server does not know.
    #[default]
    Unsaid,
    /// It was not.
    No,
    /// As a virtual PC of a known cloud.
    Virtual,
    Yes,
}

/// What a join ticket says of the player's PC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Proof {
    proven: Proven,
    linux: bool,
    /// Unix seconds.
    pass: Option<u64>,
}

impl Proof {
    /// What the ticket's `claims` say. What does not read says nothing.
    pub(super) fn of(claims: &Value) -> Self {
        Self {
            proven: match claims["guard"].as_str() {
                Some("attested") => Proven::Yes,
                Some("attested-virtual") => Proven::Virtual,
                Some("unattested") => Proven::No,
                _ => Proven::Unsaid,
            },
            linux: claims["platform"] == "linux",
            pass: claims["guard_pass"].as_u64(),
        }
    }
}

/// How a player got in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entry {
    /// The server asks for nothing, or they have what it asks for.
    Met,
    /// A test of ROME VI's own on this server.
    Test,
    /// With a pass, until this Unix second.
    Pass(u64),
}

/// The words after `ERROR` for a PC that does not meet what the server asks.
const UNPROVEN: &str = "pc-unproven";
const LINUX: &str = "linux";

/// Whether a player whose ticket says `proof`, and `test_on` which server's test they are here
/// for, meets what the server `asks` at `now` (Unix seconds).
fn rule(asks: &Asks, proof: Proof, test_on: Option<&str>, now: u64) -> Result<Entry, &'static str> {
    let Some(level) = asks.level else {
        return Ok(Entry::Met);
    };
    if test_on.is_some() && test_on == asks.server.as_deref() {
        return Ok(Entry::Test);
    }
    match (proof.proven, level) {
        (Proven::Yes, _) | (Proven::Virtual, Level::Standard) => return Ok(Entry::Met),
        _ if proof.linux && asks.linux => return Ok(Entry::Met),
        _ if proof.linux => return Err(LINUX),
        _ => {}
    }
    match proof.pass {
        // Only beside a plain "not proven": a pass is for a PC nobody found anything wrong with.
        Some(until) if proof.proven == Proven::No && now < until => Ok(Entry::Pass(until)),
        _ => Err(UNPROVEN),
    }
}

/// The door of this server: what it asks, and who came in with a pass.
pub(crate) struct Door {
    asks: RwLock<Asks>,
    /// Until when, by account: those whose last sign-in was with a pass.
    passes: Mutex<BTreeMap<String, u64>>,
}

impl Default for Door {
    fn default() -> Self {
        let asks = Asks {
            level: ASKED,
            ..Asks::default()
        };
        Self {
            asks: RwLock::new(asks),
            passes: Mutex::default(),
        }
    }
}

/// `unix` seconds as an owner reads them: `2026-12-29 18:00 UTC`.
fn spoken(unix: u64) -> String {
    i64::try_from(unix)
        .ok()
        .and_then(|unix| chrono::DateTime::from_timestamp(unix, 0))
        .map_or_else(
            || format!("Unix second {unix}"),
            |time| time.format("%Y-%m-%d %H:%M UTC").to_string(),
        )
}

impl Door {
    /// This server's id on the portal.
    pub(crate) fn set_server(&self, id: Option<String>) {
        let mut asks = self.asks.write().unwrap_or_else(|e| e.into_inner());
        asks.server = id;
    }

    /// Whether `account` may come in at `now`, and until when their sign-in here holds: for `life`,
    /// but one with a pass no longer than the pass. The log says who came in
    /// with a pass, and who was not let in.
    pub(super) fn admit(
        &self,
        account: &Account,
        now: u64,
        life: Duration,
    ) -> Result<u64, &'static str> {
        let ends = now.saturating_add(life.as_secs());
        let entry = {
            let asks = self.asks.read().unwrap_or_else(|e| e.into_inner());
            rule(&asks, account.proof, account.test_on.as_deref(), now)
        };
        let mut passes = self.passes.lock().unwrap_or_else(|e| e.into_inner());
        passes.retain(|_, until| *until > now);
        match entry {
            Ok(Entry::Pass(until)) => {
                info!(
                    "player",
                    "{} (portal account {}) comes in with a pass of ROME VI's until {}: their PC could not be proven, and nothing says that is their doing",
                    account.name,
                    account.id,
                    spoken(until)
                );
                passes.insert(account.id.clone(), until);
                Ok(ends.min(until))
            }
            Ok(Entry::Met | Entry::Test) => {
                passes.remove(&account.id);
                Ok(ends)
            }
            Err(word) => {
                passes.remove(&account.id);
                info!(
                    "player",
                    "{} (portal account {}) was not let in: this server asks for a proven PC",
                    account.name,
                    account.id
                );
                Err(word)
            }
        }
    }

    /// What the server asks and which of the players `here` (portal accounts) came in with a
    /// pass, for the console's `anticheat`.
    pub(crate) fn lines(&self, here: &[String]) -> Vec<String> {
        let level = self.asks.read().unwrap_or_else(|e| e.into_inner()).level;
        let Some(level) = level else {
            return vec!["PCs         asks for no proof of a player's PC".to_owned()];
        };
        let mut lines = vec![format!(
            "PCs         asks for a proven PC ({})",
            level.word()
        )];
        let passes = self.passes.lock().unwrap_or_else(|e| e.into_inner());
        for (account, until) in passes.iter().filter(|(account, _)| here.contains(account)) {
            lines.push(format!(
                "pass        portal account {account} is here with a pass until {}: their PC could not be proven",
                spoken(*until)
            ));
        }
        lines
    }

    /// The word of what this server asks, for the portal; none when it asks for nothing.
    pub(crate) fn asked() -> Option<&'static str> {
        ASKED.map(Level::word)
    }
}

#[cfg(test)]
mod tests;
