// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `JOIN`: a new seat.
use crate::{
    app::{Hub, Seat, SeatLink},
    identity::launcher::leases::TOKEN_FORM,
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
        let profile = crate::identity::ticket::Key::stored_in(store)
            .ok()
            .and_then(|key| key.check(ticket, now).ok())
            .and_then(|id| store.profile(id).ok().flatten())
            .ok_or(Error::Ticket)?;
        if store
            .is_banned(profile.id, now)
            .map_err(|_| Error::Ticket)?
        {
            return Err(Error::Banned);
        }
        Ok(Some((profile.id, profile.name, profile.account)))
    }

    /// `JOIN <version> guest <name> <key> [ticket] [lease]`: a new seat, and its resume token.
    pub(crate) fn join(&self, frame: &str) -> Result<(Member<'_>, String), Error> {
        let asked = Join::parse(frame)?;
        let admitted = self.admit(&asked)?;
        let (id, connection, token) = self.seat(&asked, &admitted)?;
        if let Some(account) = &admitted.account {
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

    /// Whether `asked` may join: the server's key, the ticket's account, the launcher's lease.
    fn admit(&self, asked: &Join<'_>) -> Result<Admitted, Error> {
        if !self.account_only.load(Ordering::Acquire) && !key_matches(&self.key, asked.key) {
            return Err(Error::Key);
        }
        let signed = self.signed_in(asked.ticket)?;
        let profile = signed.as_ref().map(|(id, _, _)| *id);
        self.authorize_profile(profile)?;
        if self.requires_launcher() {
            let lease = asked.lease.ok_or(Error::Launcher)?;
            if !self.launchers.valid(lease, profile) {
                return Err(Error::Launcher);
            }
        }
        let shown = signed
            .as_ref()
            .map(|(_, name, _)| name.as_str())
            .filter(|name| validate_name(name).is_ok())
            .unwrap_or(asked.name)
            .to_owned();
        Ok(Admitted {
            profile,
            shown,
            account: signed.map(|(_, _, account)| account),
        })
    }

    /// A seat for an admitted player, in the lobby: its id, its connection and its resume token.
    fn seat(
        &self,
        asked: &Join<'_>,
        admitted: &Admitted,
    ) -> Result<(PlayerId, u64, String), Error> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.expire_lobby(&mut lobby);
        if let Some(profile) = admitted.profile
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
        if let Some(lease) = asked.lease {
            self.launchers
                .bind(lease, id)
                .map_err(|_| Error::Launcher)?;
        }
        lobby.next_player = following;
        lobby.players.insert(
            id,
            Player {
                id,
                name: admitted.shown.clone(),
                motion: None,
            },
        );
        let token = token::issue();
        let connection = lobby.connect();
        let mut seat = Seat::new(
            SeatLink::new(token.clone(), asked.lease.map(str::to_owned)),
            connection,
            Instant::now(),
        );
        seat.profile = admitted.profile;
        seat.account = admitted.account.clone();
        lobby.seats.insert(id, seat);
        lobby.roster_changed();
        let signed_as = admitted
            .account
            .as_deref()
            .map(|account| format!(", portal account {account}"))
            .unwrap_or_default();
        info!(
            "player",
            "{} joined as player {} ({}/{capacity} players{signed_as})",
            admitted.shown,
            id.get(),
            lobby.players.len()
        );
        Ok((id, connection, token))
    }
}

/// A `JOIN` frame's fields.
struct Join<'a> {
    name: &'a str,
    /// The server's key; empty for none (`-` on the wire).
    key: &'a str,
    ticket: Option<&'a str>,
    lease: Option<&'a str>,
}

/// What admitting a joining player settled: their account, if signed in, and the name shown.
struct Admitted {
    profile: Option<u64>,
    shown: String,
    account: Option<String>,
}

impl<'a> Join<'a> {
    /// `JOIN <version> guest <name> <key> [ticket] [lease]`, checked word by word.
    fn parse(frame: &'a str) -> Result<Self, Error> {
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
            Some(lease) if lease.starts_with(TOKEN_FORM) => (None, Some(lease)),
            Some(ticket) => (Some(ticket), fields.next()),
        };
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        Ok(Self {
            name,
            key: if key == NO_KEY { "" } else { key },
            ticket,
            lease,
        })
    }
}

/// What a `JOIN` frame carries for "no server key".
const NO_KEY: &str = "-";
