// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A moderation command carried out on the running server: the seat taken, the ban written, the
//! connection closed (`crate::identity::moderation` parses the commands).
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::bail;
use romevi_session::PlayerId;

use crate::app::Hub;
use crate::guard::flagged::Flagged;
use crate::guard::flags::Who;
use crate::guard::settings::Action as Answer;
use crate::identity::moderation::{Action, Command, Removal, spoken_length};
use crate::identity::temporary;
use crate::store::bans::Reason;
use crate::store::staff::Done;

/// What a player the anti-cheat had removed is shown: never why.
const REMOVED: &str = "Removed by the server.";

impl Hub {
    /// Carry out `command`: the message for the administrator, or why it failed.
    pub(crate) fn moderate(&self, command: Command) -> anyhow::Result<String> {
        self.moderate_as(command, None)
    }

    /// [`Self::moderate`] for a command the console did not type itself: `who` gave it.
    pub(crate) fn moderate_as(
        &self,
        command: Command,
        who: Option<&str>,
    ) -> anyhow::Result<String> {
        let Ok(lobby) = self.lobby.lock() else {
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
        let (target, connection, removal, reason, length) = match command.action {
            Action::Unban { account } => {
                let said = self.lift_ban(account)?;
                let by = by(administrator, who);
                info!("admin", "account {account} unbanned by {by}");
                self.record_action(account, &by, "unban", "");
                return Ok(said);
            }
            Action::Remove {
                target,
                connection,
                removal,
                reason,
                length,
            } => (target, connection, removal, reason, length),
        };
        // A target that reconnected since is not removed by a command given before.
        let Some(seat) = held(&lobby, target, connection) else {
            bail!("target connection changed; repeat the command");
        };
        let profile = seat.profile;
        let banned = match removal {
            Removal::Ban => Some(self.ban_seat(seat.profile, administrator, &reason, length)?),
            Removal::Kick | Removal::Story => None,
        };
        // A kick's reason is shown to the player; a ban's game shows the ban's own words.
        let shown = match removal {
            Removal::Kick => crate::identity::moderation::shown_reason(&reason),
            Removal::Ban | Removal::Story => None,
        };
        self.take_seat(lobby, (target, connection), removal, shown)?;

        let by = by(administrator, who);
        let lasting = length.map_or_else(String::new, |seconds| {
            format!(" for {}", spoken_length(seconds))
        });
        let (what, message) = done_to(target, banned, &lasting);
        info!(
            "admin",
            "player {target} {what}{lasting} by {by} · {}",
            reason.text()
        );
        if let Some(profile) = profile {
            let action = if banned.is_some() { "ban" } else { "kick" };
            self.record_action(profile, &by, action, reason.text());
        }
        Ok(message)
    }

    /// Keeps that `by` did `action` to `profile`, for the staff.
    pub(crate) fn record_action(&self, profile: u64, by: &str, action: &str, reason: &str) {
        // A bot has no account anything could be kept for.
        let Some(staff) = self.staff.get().filter(|_| !temporary::is(profile)) else {
            return;
        };
        let done = Done {
            at: i64::try_from(now()).unwrap_or(i64::MAX),
            by: by.to_owned(),
            action: action.to_owned(),
            reason: reason.to_owned(),
        };
        if let Err(error) = staff.record(profile, done) {
            warn!("admin", "what was done to a player was not kept: {error}");
        }
    }

    /// Shows `text` in the game of `player`, or in everyone's; false when the resources, which
    /// hold the games' notices, take nothing now.
    pub(crate) fn tell(&self, player: Option<u64>, title: &str, text: &str) -> bool {
        let service = self.resources.get();
        service.is_some_and(|service| service.tell(player, title.to_owned(), text.to_owned()))
    }

    /// Take seat `target` from the connection that holds it: its game hears the removal, and the
    /// text to show with it.
    fn take_seat(
        &self,
        mut lobby: std::sync::MutexGuard<'_, crate::app::Lobby>,
        (target, connection): (u64, u64),
        removal: Removal,
        shown: Option<String>,
    ) -> anyhow::Result<()> {
        let Ok(mut pending) = self.removals.0.lock() else {
            bail!("disconnect notifications unavailable");
        };
        pending.insert(connection, (removal, shown.clone()));
        drop(pending);
        lobby.remove(PlayerId::new(target));
        drop(lobby);
        self.hang_up_saying(connection, removal.close(), shown.as_deref());
        Ok(())
    }

    /// Everyone's seat is taken, those kept for a player to come back too; each reads `why`.
    pub(crate) fn empty(&self, why: &str) {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let seats: Vec<(PlayerId, u64)> = lobby
            .seats
            .iter()
            .map(|(id, seat)| (*id, seat.connection))
            .collect();
        for (id, connection) in &seats {
            // A seat kept for someone who may come back has no connection.
            if *connection != 0 {
                let shown = Some(why.to_owned());
                self.removals.remove(*connection, Removal::Kick, shown);
            }
            lobby.remove(*id);
        }
        drop(lobby);
        for (_, connection) in seats {
            self.hang_up_saying(connection, Removal::Kick.close(), Some(why));
        }
    }

    /// Remove a player at a flag of the anti-cheat, as the owner's settings have it: a ban holds
    /// for their account whether they are still here or not. The log and the ban's record name
    /// the flag; the player is told no reason.
    pub(crate) fn remove_flagged(&self, flagged: &Flagged, action: Answer) -> anyhow::Result<()> {
        let words = flagged.words();
        let Some(reason) = Reason::parse(&words) else {
            bail!("the reason cannot be kept");
        };
        let Ok(lobby) = self.lobby.lock() else {
            bail!("session unavailable");
        };
        let connection = lobby
            .seats
            .get(&PlayerId::new(flagged.seat))
            .filter(|seat| seat.left.is_none() && seat.connection != 0)
            .map(|seat| seat.connection);
        let (removal, shown, what) = match action {
            Answer::Kick => (Removal::Kick, Some(REMOVED.to_owned()), "kicked".to_owned()),
            Answer::Ban(length) => {
                let profile = match flagged.who {
                    Who::Account(profile) => Some(profile),
                    Who::Seat(_) => None,
                };
                self.ban_seat(profile, 0, &reason, length)?;
                let lasting = length.map_or_else(String::new, |seconds| {
                    format!(" for {}", spoken_length(seconds))
                });
                (Removal::Ban, None, format!("banned{lasting}"))
            }
        };
        match connection {
            Some(connection) => {
                self.take_seat(lobby, (flagged.seat, connection), removal, shown)?;
            }
            // Gone already: a kick has nobody to remove.
            None if matches!(action, Answer::Kick) => return Ok(()),
            None => {}
        }
        let account = match flagged.who {
            Who::Account(profile) => format!(" (account {profile})"),
            Who::Seat(_) => String::new(),
        };
        info!(
            "admin",
            "player {}{account} {what} by the anti-cheat · {words}", flagged.seat
        );
        Ok(())
    }

    /// Ban the account of a seat (`profile`) for `length` seconds (`None`: for ever), and end
    /// its launchers' leases: the account.
    fn ban_seat(
        &self,
        profile: Option<u64>,
        administrator: u64,
        reason: &Reason,
        length: Option<u64>,
    ) -> anyhow::Result<u64> {
        if profile.is_some_and(temporary::is) {
            bail!("a bot has no account to ban; kick it instead");
        }
        let Some(profile) = profile else {
            bail!("target has no authenticated account");
        };
        let Some(accounts) = self.accounts.get() else {
            bail!("accounts are not configured");
        };
        let now = now();
        let until = length.map(|seconds| now.saturating_add(seconds));
        accounts
            .store()
            .ban_account(profile, administrator, reason, now, until)?;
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

/// What happened to player `target`, as the log and the administrator hear it; `banned` is the
/// account of a banned one.
fn done_to(target: u64, banned: Option<u64>, lasting: &str) -> (&'static str, String) {
    match banned {
        Some(profile) => (
            "banned",
            format!(
                "Player {target} was banned{lasting}. Account {profile}; use /unban {profile} to reverse it."
            ),
        ),
        None => ("kicked", format!("Player {target} was kicked.")),
    }
}

/// Who a moderation command is from, for the log: `who`, or the account.
fn by(administrator: u64, who: Option<&str>) -> String {
    match (who, administrator) {
        (Some(who), _) => who.to_owned(),
        (None, 0) => String::from("the console"),
        (None, account) => format!("account {account}"),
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
