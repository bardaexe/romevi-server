// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `JOIN`: a new seat.
use crate::{
    app::{Hub, Seat, SeatLink},
    identity::token::{self, key_matches},
    net::control::Member,
};
use romevi_session::{Error, PLAYER_ROLE, Player, PlayerId, VERSION, validate_name};
use std::{sync::atomic::Ordering, time::Instant};

impl Hub {
    /// What a launcher's sign-in ticket proves: the profile's id, its name and its portal
    /// account. Without accounts (or without a ticket) nothing is checked.
    pub(crate) fn signed_in(
        &self,
        ticket: Option<&str>,
    ) -> Result<Option<(u64, String, String)>, Error> {
        let (Some(ticket), Some(accounts)) = (ticket, self.accounts.get()) else {
            return Ok(None);
        };
        let store = accounts.store();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let profile = store
            .ticket_key()
            .ok()
            .and_then(|key| key.check(ticket, now).ok())
            .and_then(|id| store.profile(id).ok().flatten())
            .ok_or(Error::Ticket)?;
        if store.is_banned(profile.id).map_err(|_| Error::Ticket)? {
            return Err(Error::Banned);
        }
        Ok(Some((profile.id, profile.name, profile.account)))
    }

    /// `JOIN <version> guest <name> <key> [ticket] [lease]`: a new seat, and its resume token.
    pub(crate) fn join(&self, frame: &str) -> Result<(Member<'_>, String), Error> {
        let mut fields = frame.split_whitespace();
        if fields.next() != Some("JOIN") {
            return Err(Error::BadFrame);
        }
        if fields.next() != Some(VERSION) {
            return Err(Error::Version);
        }
        if fields.next() != Some(PLAYER_ROLE) {
            return Err(Error::BadFrame);
        }
        let name = fields.next().ok_or(Error::BadFrame)?;
        validate_name(name).map_err(|_| Error::Name)?;
        let key = fields.next().ok_or(Error::BadFrame)?;
        // A lease is told from a ticket by its prefix; a ticket comes first.
        let (ticket, lease) = match fields.next() {
            None => (None, None),
            Some(lease) if lease.starts_with("l1.") => (None, Some(lease)),
            Some(ticket) => (Some(ticket), fields.next()),
        };
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        let key = if key == "-" { "" } else { key };
        if !self.account_only.load(Ordering::Acquire) && !key_matches(&self.key, key) {
            return Err(Error::Key);
        }
        let signed = self.signed_in(ticket)?;
        let profile = signed.as_ref().map(|(id, _, _)| *id);
        self.authorize_profile(profile)?;
        if self.requires_launcher() {
            let lease = lease.ok_or(Error::Launcher)?;
            if !self.launchers.valid(lease, profile) {
                return Err(Error::Launcher);
            }
        }
        let shown = signed
            .as_ref()
            .map(|(_, name, _)| name.as_str())
            .filter(|name| validate_name(name).is_ok())
            .unwrap_or(name)
            .to_owned();
        let account = signed.map(|(_, _, account)| account);

        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.expire_lobby(&mut lobby);
        if let Some(profile) = profile
            && lobby
                .seats
                .values()
                .any(|seat| seat.profile == Some(profile))
        {
            return Err(Error::Ticket);
        }
        let capacity = self.capacity.load(Ordering::Acquire);
        if lobby.players.len() >= capacity {
            return Err(Error::Full);
        }
        // Player ids stay below entity ids.
        let number = lobby.next_player;
        if number >= u64::from(romevi_session::entity::ENTITY_BASE) {
            return Err(Error::Full);
        }
        let following = number.checked_add(1).ok_or(Error::Full)?;
        let id = PlayerId::new(number);
        if let Some(lease) = lease {
            self.launchers
                .bind(lease, id)
                .map_err(|_| Error::Launcher)?;
        }
        lobby.next_player = following;
        lobby.players.insert(
            id,
            Player {
                id,
                name: shown.clone(),
                motion: None,
            },
        );
        let token = token::issue();
        let connection = lobby.connect();
        let mut seat = Seat::new(
            SeatLink::new(token.clone(), lease.map(str::to_owned)),
            connection,
            Instant::now(),
        );
        seat.profile = profile;
        seat.account = account.clone();
        lobby.seats.insert(id, seat);
        lobby.revision += 1;
        let signed_as = account
            .as_deref()
            .map(|account| format!(", portal account {account}"))
            .unwrap_or_default();
        info!(
            "player",
            "{shown} joined as player {} ({}/{capacity} players{signed_as})",
            id.get(),
            lobby.players.len()
        );
        drop(lobby);
        if let Some(account) = &account {
            self.money_seen(account);
        }
        Ok((
            Member {
                shared: self,
                id,
                connection,
            },
            token,
        ))
    }
}
