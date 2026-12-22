// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A moderation command carried out on the running server: the seat taken, the ban written, the
//! connection closed (`crate::identity::moderation` parses the commands).
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::bail;
use romevi_session::PlayerId;

use crate::app::Hub;
use crate::identity::moderation::{Action, Command, Removal};
use crate::store::bans::Reason;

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
        // A kick's reason is shown to the player; a ban's game shows the ban's own words.
        let shown = match removal {
            Removal::Kick => crate::identity::moderation::shown_reason(&reason),
            Removal::Ban | Removal::Story => None,
        };
        pending.insert(connection, (removal, shown.clone()));
        drop(pending);
        lobby.remove(PlayerId::new(target));
        drop(lobby);
        self.hang_up_saying(connection, removal.close(), shown.as_deref());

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
