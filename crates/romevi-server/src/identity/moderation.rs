// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Kick, ban and unban: from the host console (source 0), or from a player through a resource
//! once the resource host checked their permission. A removed player's game hears why at once:
//! its connection is closed with the removal's code, and a request it already sent is answered
//! with the removal's error.

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_quic::Close;
use romevi_session::Error;

use crate::store::bans::Reason;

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
    /// The error the removed game is answered with; a kick carries its `reason` when one was
    /// given.
    fn error(self, reason: Option<String>) -> Error {
        match self {
            Removal::Kick => Error::Kicked(reason),
            Removal::Ban => Error::Banned,
            Removal::Story => Error::Story,
        }
    }

    pub(crate) fn close(self) -> Close {
        match self {
            Removal::Kick => Close::Kicked,
            Removal::Ban => Close::Banned,
            Removal::Story => Close::Story,
        }
    }
}

/// The removal each connection is still to be told of, by connection, with the reason its
/// player is shown (a kick's, when one was given).
#[derive(Default)]
pub(crate) struct Pending(pub(crate) Mutex<BTreeMap<u64, (Removal, Option<String>)>>);

impl Pending {
    /// The error the connection's next request is answered with, once.
    pub(crate) fn take(&self, connection: u64) -> Option<Error> {
        let (removal, reason) = self.0.lock().ok()?.remove(&connection)?;
        Some(removal.error(reason))
    }

    /// Tell the connection why its seat is gone, on its next request (if one comes before the
    /// connection is closed with the same reason).
    pub(crate) fn remove(&self, connection: u64, removal: Removal, reason: Option<String>) {
        if let Ok(mut pending) = self.0.lock() {
            pending.insert(connection, (removal, reason));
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
        /// How long a ban lasts, in seconds; `None` for ever (and for a kick).
        length: Option<u64>,
    },
    /// Lift the ban on the profile `account`.
    Unban { account: u64 },
}

/// The server's own commands a player may run (`player:RunCommand(line)`), with the ACE.
pub(crate) const PLAYER_COMMANDS: [&str; 3] = ["kick", "ban", "unban"];

const USAGE: &str =
    "Use /kick <player> [reason], /ban <player> [length] [reason], or /unban <account>.";
const UNBAN_USAGE: &str = "Use /unban <account>.";
const NOT_CONNECTED: &str = "Player is not connected.";
const BAD_REASON: &str = "The reason must contain 1 to 256 bytes without control characters.";
const SOURCE_GONE: &str = "Administrator is no longer connected.";
const DEFAULT_REASON: &str = "Removed by an administrator.";
const BAD_LENGTH: &str = "A ban lasts 1m to 3650d: whole minutes (30m), hours (12h) or days (7d).";

/// The longest ban that ends, in seconds (ten years); a longer one is a ban for ever.
pub(crate) const LONGEST_BAN: u64 = 3650 * SECONDS_PER_DAY;

/// Seconds in a minute, an hour and a day: the units a ban's length is given in.
const SECONDS_PER_MINUTE: u64 = 60;
const SECONDS_PER_HOUR: u64 = 60 * SECONDS_PER_MINUTE;
const SECONDS_PER_DAY: u64 = 24 * SECONDS_PER_HOUR;

/// `word` as a ban's length in seconds: whole minutes, hours or days (`30m`, `12h`, `7d`).
/// `None` when it is no length at all (a reason's first word); `Some(Err)` when it is one
/// outside 1 minute to [`LONGEST_BAN`].
fn ban_length(word: &str) -> Option<Result<u64, &'static str>> {
    let unit = match word.chars().last()?.to_ascii_lowercase() {
        'm' => SECONDS_PER_MINUTE,
        'h' => SECONDS_PER_HOUR,
        'd' => SECONDS_PER_DAY,
        _ => return None,
    };
    let count = &word[..word.len() - 1];
    if count.is_empty() || !count.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let seconds = count
        .parse::<u64>()
        .ok()
        .and_then(|count| count.checked_mul(unit))
        .filter(|seconds| (1..=LONGEST_BAN).contains(seconds));
    Some(seconds.ok_or(BAD_LENGTH))
}

/// A length like `2h` for `seconds`, in the largest unit that divides it.
pub(crate) fn spoken_length(seconds: u64) -> String {
    match seconds {
        _ if seconds.is_multiple_of(SECONDS_PER_DAY) => format!("{}d", seconds / SECONDS_PER_DAY),
        _ if seconds.is_multiple_of(SECONDS_PER_HOUR) => format!("{}h", seconds / SECONDS_PER_HOUR),
        _ => format!("{}m", seconds / SECONDS_PER_MINUTE),
    }
}

/// What a removed player is shown of `reason`: none for the reason given when none was (their
/// game shows its own general words then).
pub(crate) fn shown_reason(reason: &Reason) -> Option<String> {
    (reason.text() != DEFAULT_REASON).then(|| reason.text().to_owned())
}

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
        let mut words: Vec<&str> = words.collect();
        let length = match words.first().filter(|_| command == "ban") {
            Some(first) => ban_length(first).transpose()?,
            None => None,
        };
        if length.is_some() {
            words.remove(0);
        }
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
            length,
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
            length: None,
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

    fn ban_lasting(line: &str, players: &BTreeMap<u64, u64>) -> (Option<u64>, String) {
        let Some(Ok(Command {
            action: Action::Remove { length, reason, .. },
            ..
        })) = parse(line, 0, players)
        else {
            panic!("{line}: a removal");
        };
        (length, reason.text().to_owned())
    }

    #[test]
    fn a_bans_length_comes_before_its_reason() {
        let players = connected(&[(3, 30)]);
        let hours = |count: u64| Some(count * SECONDS_PER_HOUR);
        assert_eq!(
            ban_lasting("ban 3 2h spam", &players),
            (hours(2), "spam".into())
        );
        assert_eq!(
            ban_lasting("ban 3 30M", &players),
            (Some(30 * SECONDS_PER_MINUTE), DEFAULT_REASON.into())
        );
        assert_eq!(
            ban_lasting("ban 3 3650d", &players),
            (Some(LONGEST_BAN), DEFAULT_REASON.into())
        );
        assert_eq!(
            ban_lasting("ban 3 cheating 2h", &players),
            (None, "cheating 2h".into())
        );
        assert_eq!(
            ban_lasting("ban 3 h spam", &players),
            (None, "h spam".into())
        );
        // A kick keeps every word as its reason.
        assert_eq!(
            ban_lasting("kick 3 5m break", &players),
            (None, "5m break".into())
        );
        assert_eq!(refused("ban 3 0m spam", 0, &players), BAD_LENGTH);
        assert_eq!(refused("ban 3 3651d", 0, &players), BAD_LENGTH);
        assert_eq!(
            refused("ban 3 99999999999999999999d", 0, &players),
            BAD_LENGTH
        );
        assert_eq!(spoken_length(2 * SECONDS_PER_HOUR), "2h");
        assert_eq!(spoken_length(90 * SECONDS_PER_MINUTE), "90m");
        assert_eq!(spoken_length(7 * SECONDS_PER_DAY), "7d");
    }

    #[test]
    fn a_pending_removal_is_told_once() {
        let pending = Pending::default();
        pending.remove(1, Removal::Kick, Some("Spam".into()));
        pending.remove(2, Removal::Ban, None);
        pending.remove(3, Removal::Story, None);
        assert!(matches!(pending.take(1), Some(Error::Kicked(Some(text))) if text == "Spam"));
        assert!(pending.take(1).is_none());
        assert!(matches!(pending.take(2), Some(Error::Banned)));
        assert!(matches!(pending.take(3), Some(Error::Story)));
        pending.remove(4, Removal::Kick, None);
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
                length: None,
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
        let store = crate::store::accounts::Store::in_memory();
        let profile = store.sign_in("account-rowdy", "Rowdy", 1).unwrap().id;
        let ticket = crate::identity::ticket::Key::stored_in(&store)
            .unwrap()
            .issue(profile, u64::MAX / 2);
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
        assert!(!store.is_banned(profile, 1).unwrap());
        assert!(shared.launchers.valid(&lease, Some(profile)));
        assert_eq!(shared.lobby.lock().unwrap().seats.len(), 1);

        let message = shared.moderate(ban(target, connection)).unwrap();
        assert_eq!(
            message,
            format!(
                "Player {target} was banned. Account {profile}; use /unban {profile} to reverse it."
            )
        );
        assert!(store.is_banned(profile, 1).unwrap());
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
        assert!(!store.is_banned(profile, 1).unwrap());
        assert_eq!(
            shared.moderate(unban(profile)).unwrap_err().to_string(),
            "account is not banned"
        );
    }
}
