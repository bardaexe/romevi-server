// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Kick, ban and unban: from the host console (source 0), or from a player through a resource
//! once the resource host checked their permission. A removed player's game hears why at once:
//! its connection is closed with the removal's code, and a request it already sent is answered
//! with the removal's error.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::bail;
use romevi_quic::Close;
use romevi_session::{Error, PlayerId};

use crate::{accounts::moderation::Reason, app::Hub};

/// Why a seat was taken.
#[derive(Clone, Copy)]
pub(crate) enum Removal {
    /// By a moderator.
    Kick,
    Ban,
    /// The game did not reach free roam in time.
    Story,
}

impl Removal {
    fn error(self) -> Error {
        match self {
            Removal::Kick => Error::Kicked,
            Removal::Ban => Error::Banned,
            Removal::Story => Error::Story,
        }
    }

    fn close(self) -> Close {
        match self {
            Removal::Kick => Close::Kicked,
            Removal::Ban => Close::Banned,
            Removal::Story => Close::Story,
        }
    }
}

/// The removal each connection is still to be told of, by connection.
#[derive(Default)]
pub(crate) struct Pending(Mutex<BTreeMap<u64, Removal>>);

impl Pending {
    /// The error the connection's next request is answered with, once.
    pub(crate) fn take(&self, connection: u64) -> Option<Error> {
        self.0.lock().ok()?.remove(&connection).map(Removal::error)
    }

    /// Tell the connection why its seat is gone, on its next request (if one comes before the
    /// connection is closed with the same reason).
    pub(crate) fn remove(&self, connection: u64, removal: Removal) {
        if let Ok(mut pending) = self.0.lock() {
            pending.insert(connection, removal);
        }
    }

    /// The connection ended: nothing is left to tell it.
    pub(crate) fn forget(&self, connection: u64) {
        match self.0.lock() {
            Ok(mut pending) => {
                pending.remove(&connection);
            }
            Err(error) => debug!("admin", "cleaning up a removal failed: {error}"),
        }
    }
}

/// A moderation command, parsed.
pub(crate) struct Command {
    /// The player who gave it; 0 is the console.
    pub source: u64,
    /// The source's connection when it gave it (0 for the console).
    pub connection: u64,
    pub action: Action,
}

pub(crate) enum Action {
    /// Take the seat of `target`, if it is still on `connection`.
    Remove {
        target: u64,
        connection: u64,
        removal: Removal,
        reason: Reason,
    },
    /// Lift the ban on the profile `account`.
    Unban { account: u64 },
}

/// The server's own commands a player may run (`player:RunCommand(line)`), with the ACE.
pub(crate) const PLAYER_COMMANDS: [&str; 3] = ["kick", "ban", "unban"];

const USAGE: &str = "Use /kick <player> [reason], /ban <player> <reason>, or /unban <account>.";
const UNBAN_USAGE: &str = "Use /unban <account>.";
const NOT_CONNECTED: &str = "Player is not connected.";
const BAD_REASON: &str = "The reason must contain 1 to 256 bytes without control characters.";
const SOURCE_GONE: &str = "Administrator is no longer connected.";
const DEFAULT_REASON: &str = "Removed by an administrator.";

/// `line` as a moderation command from `source`, with `connections` the connection of every
/// player connected now (0: none). `None` when it is not one of these commands; a command with
/// wrong arguments is still consumed (`Some(Err(message for the administrator))`).
pub(crate) fn parse(
    line: &str,
    source: u64,
    connections: &BTreeMap<u64, u64>,
) -> Option<Result<Command, &'static str>> {
    let mut words = line.trim_start().trim_start_matches('/').split_whitespace();
    let first = words.next()?;
    let command = *PLAYER_COMMANDS
        .iter()
        .find(|command| command.eq_ignore_ascii_case(first))?;
    Some(arguments(command, words, source, connections))
}

/// The rest of a recognised command `command` (one of [`PLAYER_COMMANDS`]).
fn arguments<'a>(
    command: &str,
    mut words: impl Iterator<Item = &'a str>,
    source: u64,
    connections: &BTreeMap<u64, u64>,
) -> Result<Command, &'static str> {
    let connected = |player: u64| connections.get(&player).copied().filter(|c| *c != 0);
    let number = words
        .next()
        .and_then(|word| word.parse::<u64>().ok())
        .filter(|number| *number != 0)
        .ok_or(USAGE)?;
    let action = if command == "unban" {
        if words.next().is_some() {
            return Err(UNBAN_USAGE);
        }
        Action::Unban { account: number }
    } else {
        let connection = connected(number).ok_or(NOT_CONNECTED)?;
        let words: Vec<&str> = words.collect();
        let reason = if words.is_empty() {
            DEFAULT_REASON.to_owned()
        } else {
            words.join(" ")
        };
        Action::Remove {
            target: number,
            connection,
            removal: if command == "ban" {
                Removal::Ban
            } else {
                Removal::Kick
            },
            reason: Reason::parse(&reason).ok_or(BAD_REASON)?,
        }
    };
    let connection = if source == 0 {
        0
    } else {
        connected(source).ok_or(SOURCE_GONE)?
    };
    Ok(Command {
        source,
        connection,
        action,
    })
}

impl Hub {
    /// Carry out `command`: the message for the administrator, or why it failed.
    pub(crate) fn moderate(&self, command: Command) -> anyhow::Result<String> {
        let Ok(mut lobby) = self.lobby.lock() else {
            bail!("session unavailable");
        };
        // The console acts as account 0; a player only while their seat is still theirs.
        let administrator = match command.source {
            0 => 0,
            source => match held(&lobby, source, command.connection).and_then(|s| s.profile) {
                Some(profile) => profile,
                None => bail!("administrator account is no longer connected"),
            },
        };
        let (target, connection, removal, reason) = match command.action {
            Action::Unban { account } => return self.lift_ban(account),
            Action::Remove {
                target,
                connection,
                removal,
                reason,
            } => (target, connection, removal, reason),
        };
        // A target that reconnected since is not removed by a command given before.
        let Some(seat) = held(&lobby, target, connection) else {
            bail!("target connection changed; repeat the command");
        };
        let banned = match removal {
            Removal::Ban => Some(self.ban_seat(seat.profile, administrator, &reason)?),
            Removal::Kick | Removal::Story => None,
        };
        let Ok(mut pending) = self.removals.0.lock() else {
            bail!("disconnect notifications unavailable");
        };
        pending.insert(connection, removal);
        drop(pending);
        lobby.remove(PlayerId::new(target));
        drop(lobby);
        self.hang_up(connection, removal.close());

        let by = if administrator == 0 {
            String::from("the console")
        } else {
            format!("account {administrator}")
        };
        let (what, message) = match banned {
            Some(profile) => (
                "banned",
                format!(
                    "Player {target} was banned. Account {profile}; use /unban {profile} to reverse it."
                ),
            ),
            None => ("kicked", format!("Player {target} was kicked.")),
        };
        info!(
            "admin",
            "player {target} {what} by {by} · {}",
            reason.text()
        );
        Ok(message)
    }

    /// Ban the account of a seat (`profile`), and end its launchers' leases: the account.
    fn ban_seat(
        &self,
        profile: Option<u64>,
        administrator: u64,
        reason: &Reason,
    ) -> anyhow::Result<u64> {
        let Some(profile) = profile else {
            bail!("target has no authenticated account");
        };
        let Some(accounts) = self.accounts.get() else {
            bail!("accounts are not configured");
        };
        accounts
            .store()
            .ban_account(profile, administrator, reason, now())?;
        self.launchers.revoke_profile(profile);
        Ok(profile)
    }

    /// `unban <account>`.
    fn lift_ban(&self, account: u64) -> anyhow::Result<String> {
        let Some(accounts) = self.accounts.get() else {
            bail!("accounts are not configured");
        };
        match accounts.store().unban_account(account)? {
            true => Ok(format!("Account {account} was unbanned.")),
            false => bail!("account is not banned"),
        }
    }
}

/// The seat of `player`, if `connection` still holds it.
fn held(lobby: &crate::app::Lobby, player: u64, connection: u64) -> Option<&crate::app::Seat> {
    let seat = lobby.seats.get(&PlayerId::new(player))?;
    (seat.left.is_none() && seat.connection == connection).then_some(seat)
}

/// Unix seconds now (0 before 1970).
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::VERSION;

    fn connected(players: &[(u64, u64)]) -> BTreeMap<u64, u64> {
        players.iter().copied().collect()
    }

    fn refused(line: &str, source: u64, connections: &BTreeMap<u64, u64>) -> &'static str {
        match parse(line, source, connections) {
            Some(Err(message)) => message,
            Some(Ok(_)) => panic!("{line}: taken"),
            None => panic!("{line}: not a command"),
        }
    }

    #[test]
    fn commands_are_parsed_with_their_arguments_checked() {
        let players = connected(&[(3, 30), (4, 40), (5, 0)]);
        assert!(parse("say hi", 0, &players).is_none());
        assert!(parse("", 0, &players).is_none());
        let Some(Ok(kick)) = parse("/KICK 3", 0, &players) else {
            panic!("a kick");
        };
        assert_eq!((kick.source, kick.connection), (0, 0));
        let Action::Remove {
            target: 3,
            connection: 30,
            removal: Removal::Kick,
            reason,
        } = kick.action
        else {
            panic!("a kick of player 3");
        };
        assert_eq!(reason.text(), "Removed by an administrator.");
        let Some(Ok(kick)) = parse("kick 3 too  many   spaces", 4, &players) else {
            panic!("a kick");
        };
        assert_eq!((kick.source, kick.connection), (4, 40));
        let Action::Remove { reason, .. } = kick.action else {
            panic!("a kick");
        };
        assert_eq!(reason.text(), "too many spaces");
        let Some(Ok(ban)) = parse("//ban 3 cheating", 0, &players) else {
            panic!("a ban");
        };
        assert!(matches!(
            ban.action,
            Action::Remove {
                removal: Removal::Ban,
                ..
            }
        ));
        let Some(Ok(unban)) = parse("Unban 99", 0, &players) else {
            panic!("an unban");
        };
        assert!(matches!(unban.action, Action::Unban { account: 99 }));

        assert_eq!(refused("ban 0", 0, &players), USAGE);
        assert_eq!(refused("ban x", 0, &players), USAGE);
        assert_eq!(refused("kick", 0, &players), USAGE);
        assert_eq!(
            refused("unban 5 extra", 0, &players),
            "Use /unban <account>."
        );
        assert_eq!(refused("kick 9", 0, &players), "Player is not connected.");
        assert_eq!(refused("kick 5", 0, &players), "Player is not connected.");
        assert_eq!(
            refused(&format!("kick 3 {}", "a".repeat(300)), 0, &players),
            "The reason must contain 1 to 256 bytes without control characters."
        );
        assert_eq!(
            refused("kick 3", 8, &players),
            "Administrator is no longer connected."
        );
        assert_eq!(
            refused("unban 7", 5, &players),
            "Administrator is no longer connected."
        );
    }

    #[test]
    fn a_pending_removal_is_told_once() {
        let pending = Pending::default();
        pending.remove(1, Removal::Kick);
        pending.remove(2, Removal::Ban);
        pending.remove(3, Removal::Story);
        assert!(matches!(pending.take(1), Some(Error::Kicked)));
        assert!(pending.take(1).is_none());
        assert!(matches!(pending.take(2), Some(Error::Banned)));
        assert!(matches!(pending.take(3), Some(Error::Story)));
        pending.remove(4, Removal::Kick);
        pending.forget(4);
        assert!(pending.take(4).is_none());
        pending.forget(5);
    }

    fn ban(target: u64, connection: u64) -> Command {
        Command {
            source: 0,
            connection: 0,
            action: Action::Remove {
                target,
                connection,
                removal: Removal::Ban,
                reason: Reason::parse("Repeated disruption").unwrap(),
            },
        }
    }

    #[test]
    fn a_ban_ends_the_seat_and_the_leases_and_an_unban_lifts_it_once() {
        // An account server with a signed-in player seated on a lease.
        let server = crate::Server::bind_accounts(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        let store = crate::accounts::Store::in_memory();
        let profile = store.sign_in("account-rowdy", "Rowdy", 1).unwrap().id;
        let ticket = store.ticket_key().unwrap().issue(profile, u64::MAX / 2);
        server.set_accounts(
            crate::identity::auth::Auth::new(store, crate::identity::auth::portal::testing::keys())
                .unwrap(),
        );
        let shared = &server.shared;
        let store = shared.accounts.get().unwrap().store();
        let lease = shared.launchers.issue(Some(profile)).unwrap();
        let (member, _) = shared
            .join(&format!("JOIN {VERSION} guest Rowdy - {ticket} {lease}"))
            .expect("joined");
        let (target, connection) = (member.id.get(), member.connection);

        // A command given for an earlier connection of the player: refused, nothing happens.
        let stale = shared.moderate(ban(target, connection + 1)).unwrap_err();
        assert_eq!(
            stale.to_string(),
            "target connection changed; repeat the command"
        );
        assert!(!store.is_banned(profile).unwrap());
        assert!(shared.launchers.valid(&lease, Some(profile)));
        assert_eq!(shared.lobby.lock().unwrap().seats.len(), 1);

        let message = shared.moderate(ban(target, connection)).unwrap();
        assert_eq!(
            message,
            format!(
                "Player {target} was banned. Account {profile}; use /unban {profile} to reverse it."
            )
        );
        assert!(store.is_banned(profile).unwrap());
        assert!(!shared.launchers.valid(&lease, Some(profile)));
        assert!(shared.lobby.lock().unwrap().seats.is_empty());
        assert!(matches!(
            shared.removals.take(connection),
            Some(Error::Banned)
        ));

        let unban = |account| Command {
            source: 0,
            connection: 0,
            action: Action::Unban { account },
        };
        assert_eq!(
            shared.moderate(unban(profile)).unwrap(),
            format!("Account {profile} was unbanned.")
        );
        assert!(!store.is_banned(profile).unwrap());
        assert_eq!(
            shared.moderate(unban(profile)).unwrap_err().to_string(),
            "account is not banned"
        );
    }
}
