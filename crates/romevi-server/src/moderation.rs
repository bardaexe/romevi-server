// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands arrive only through the authenticated resource command route or host console.
use crate::{Shared, accounts::moderation::Reason};
use anyhow::{Context, ensure};
use romevi_quic::Close;
use romevi_session::{Error, PlayerId};
use std::{collections::BTreeMap, sync::Mutex};

#[derive(Clone, Copy)]
pub(super) enum Removal {
    Kick,
    Ban,
    /// The game did not reach free roam in time.
    Story,
}
#[derive(Default)]
pub(super) struct Pending(Mutex<BTreeMap<u64, Removal>>);
impl Pending {
    pub(super) fn take(&self, connection: u64) -> Option<Error> {
        let removal = self.0.lock().ok()?.remove(&connection)?;
        Some(match removal {
            Removal::Kick => Error::Kicked,
            Removal::Ban => Error::Banned,
            Removal::Story => Error::Story,
        })
    }
    /// Tell the connection why its seat is gone, on its next request (if one comes before the
    /// connection is closed with the same reason).
    pub(super) fn remove(&self, connection: u64, removal: Removal) {
        if let Ok(mut pending) = self.0.lock() {
            pending.insert(connection, removal);
        }
    }
    pub(super) fn forget(&self, connection: u64) {
        match self.0.lock() {
            Ok(mut pending) => {
                pending.remove(&connection);
            }
            Err(error) => debug!("admin", "cleaning up a removal failed: {error}"),
        }
    }
}

pub(super) struct Command {
    pub source: u64,
    pub connection: u64,
    pub action: Action,
}
pub(super) enum Action {
    Remove {
        target: u64,
        connection: u64,
        removal: Removal,
        reason: Reason,
    },
    Unban {
        account: u64,
    },
}

/// A recognized command is consumed even when its arguments are invalid.
/// The server's own commands a player may run (`player:RunCommand(line)`), with the ACE.
pub(crate) const PLAYER_COMMANDS: [&str; 3] = ["kick", "ban", "unban"];

pub(super) fn parse(
    line: &str,
    source: u64,
    connections: &BTreeMap<u64, u64>,
) -> Option<Result<Command, &'static str>> {
    let mut fields = line.trim_start_matches('/').split_whitespace();
    let name = fields.next()?;
    if !PLAYER_COMMANDS
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
    {
        return None;
    }
    let build = || {
        let id = fields
            .next()
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|id| *id != 0)
            .ok_or("Use /kick <player> [reason], /ban <player> <reason>, or /unban <account>.")?;
        let action = if name.eq_ignore_ascii_case("unban") {
            if fields.next().is_some() {
                return Err("Use /unban <account>.");
            }
            Action::Unban { account: id }
        } else {
            let connection = connections
                .get(&id)
                .copied()
                .filter(|connection| *connection != 0)
                .ok_or("Player is not connected.")?;
            let text = fields.collect::<Vec<_>>().join(" ");
            let reason = Reason::parse(if text.is_empty() {
                "Removed by an administrator."
            } else {
                &text
            })
            .ok_or("The reason must contain 1 to 256 bytes without control characters.")?;
            let removal = if name.eq_ignore_ascii_case("ban") {
                Removal::Ban
            } else {
                Removal::Kick
            };
            Action::Remove {
                target: id,
                connection,
                removal,
                reason,
            }
        };
        let connection = if source == 0 {
            0
        } else {
            connections
                .get(&source)
                .copied()
                .filter(|connection| *connection != 0)
                .ok_or("Administrator is no longer connected.")?
        };
        Ok(Command {
            source,
            connection,
            action,
        })
    };
    Some(build())
}

impl Shared {
    pub(super) fn moderate(&self, command: Command) -> anyhow::Result<String> {
        let mut lobby = self
            .lobby
            .lock()
            .map_err(|_| anyhow::anyhow!("session unavailable"))?;
        let administrator = if command.source == 0 {
            0
        } else {
            lobby
                .seats
                .get(&PlayerId::new(command.source))
                .filter(|seat| seat.connection == command.connection && seat.left.is_none())
                .and_then(|seat| seat.profile)
                .context("administrator account is no longer connected")?
        };
        match command.action {
            Action::Unban { account } => {
                let store = self
                    .accounts
                    .get()
                    .context("accounts are not configured")?
                    .store();
                ensure!(store.unban_account(account)?, "account is not banned");
                Ok(format!("Account {account} was unbanned."))
            }
            Action::Remove {
                target,
                connection,
                removal,
                reason,
            } => {
                let id = PlayerId::new(target);
                let seat = lobby
                    .seats
                    .get(&id)
                    .filter(|seat| seat.connection == connection && seat.left.is_none())
                    .context("target connection changed; repeat the command")?;
                let profile = seat.profile;
                let message = match removal {
                    Removal::Kick | Removal::Story => format!("Player {target} was kicked."),
                    Removal::Ban => {
                        let profile = profile.context("target has no authenticated account")?;
                        let store = self
                            .accounts
                            .get()
                            .context("accounts are not configured")?
                            .store();
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)?
                            .as_secs();
                        store.ban_account(profile, administrator, &reason, now)?;
                        self.launchers.revoke_profile(profile);
                        format!(
                            "Player {target} was banned. Account {profile}; use /unban {profile} to reverse it."
                        )
                    }
                };
                // Reserve the disconnect notification before removing the seat.
                // Member::drop erases it on every socket-exit path.
                self.removals
                    .0
                    .lock()
                    .map_err(|_| anyhow::anyhow!("disconnect notifications unavailable"))?
                    .insert(connection, removal);
                lobby.remove(id);
                drop(lobby);
                // The game hears it at once: its connection is closed with the removal's code.
                self.hang_up(
                    connection,
                    match removal {
                        Removal::Kick => Close::Kicked,
                        Removal::Ban => Close::Banned,
                        Removal::Story => Close::Story,
                    },
                );
                let by = if administrator == 0 {
                    "the console".to_owned()
                } else {
                    format!("account {administrator}")
                };
                let what = match removal {
                    Removal::Kick | Removal::Story => "kicked",
                    Removal::Ban => "banned",
                };
                info!(
                    "admin",
                    "player {target} {what} by {by} · {}",
                    reason.text()
                );
                Ok(message)
            }
        }
    }
}
