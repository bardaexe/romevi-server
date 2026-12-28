// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `JOIN`: a new seat, at once, or once the resources let the player in (`held.rs`).
use crate::{
    app::{Hub, Seat, SeatLink},
    identity::arrivals::Newcomer,
    identity::launcher::leases::TOKEN_FORM,
    identity::{
        temporary,
        token::{self, key_matches},
    },
    net::control::Member,
};
use romevi_session::{Duplex, Error, PLAYER_ROLE, Player, PlayerId, VERSION, Wire, validate_name};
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

    /// `JOIN <version> guest <name> <key> [ticket] [lease]` on a control stream: a new seat,
    /// and its resume token. While a resource listens to `Player.OnConnecting`, the player
    /// waits for the resources first, hearing `HELD` lines on `wire` (`held.rs`).
    pub(crate) fn join_over<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        frame: &str,
    ) -> Result<(Member<'_>, String), Error> {
        let asked = Join::parse(frame)?;
        let who = self.admit(&asked)?;
        let (id, connection, token) = if self.connecting_heard() {
            info!("player", "{} is connecting: the resources decide", who.name);
            self.wait_held(wire, who)?
        } else {
            self.seat_now(&who)?
        };
        Ok((
            Member {
                shared: self,
                id,
                connection,
            },
            token,
        ))
    }

    /// [`Hub::join_over`] without a control stream (the tests' way in): the seat at once.
    #[cfg(test)]
    pub(crate) fn join(&self, frame: &str) -> Result<(Member<'_>, String), Error> {
        let who = self.admit(&Join::parse(frame)?)?;
        let (id, connection, token) = self.seat_now(&who)?;
        Ok((
            Member {
                shared: self,
                id,
                connection,
            },
            token,
        ))
    }

    /// A seat for `who` now: refused while someone of the same profile is connecting.
    fn seat_now(&self, who: &Newcomer) -> Result<(PlayerId, u64, String), Error> {
        if who.profile.is_some_and(|profile| self.arriving(profile)) {
            return Err(Error::Ticket);
        }
        let seat = self.seat(who)?;
        if let Some(account) = &who.account {
            self.money_seen(account);
        }
        Ok(seat)
    }

    /// Whether `asked` may join: the server's key, the ticket's account, the launcher's lease.
    fn admit(&self, asked: &Join<'_>) -> Result<Newcomer, Error> {
        if !self.account_only.load(Ordering::Acquire) && !key_matches(&self.key, asked.key) {
            return Err(Error::Key);
        }
        let signed = self.signed_in(asked.ticket)?;
        let profile = signed.as_ref().map(|(id, _, _)| *id);
        self.authorize_profile(profile)?;
        // A development server's bots: a profile for as long as they are here.
        let profile = match profile {
            None if self.development.load(Ordering::Acquire) => Some(temporary::profile()?),
            profile => profile,
        };
        if self.requires_launcher() {
            let lease = asked.lease.ok_or(Error::Launcher)?;
            if !self.launchers.valid(lease, profile) {
                return Err(Error::Launcher);
            }
        }
        self.check_mods(asked.lease)?;
        // The name the game sends counts only where nobody signs in: a development server's bots.
        let shown = match &signed {
            Some((_, name, _)) => name,
            None => asked.name,
        };
        validate_name(shown).map_err(|_| Error::Name)?;
        let shown = shown.to_owned();
        Ok(Newcomer {
            name: shown,
            account: signed.map(|(_, _, account)| account),
            profile,
            lease: asked.lease.map(str::to_owned),
        })
    }

    /// A seat for an admitted player, in the lobby: its id, its connection and its resume token.
    pub(crate) fn seat(&self, admitted: &Newcomer) -> Result<(PlayerId, u64, String), Error> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.expire_lobby(&mut lobby);
        // Again under the lobby's lock: the owner may have changed the mods since they were
        // admitted, and whoever changes them empties the lobby under it.
        self.check_mods(admitted.lease.as_deref())?;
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
        if let Some(lease) = admitted.lease.as_deref() {
            self.launchers
                .bind(lease, id)
                .map_err(|_| Error::Launcher)?;
        }
        lobby.next_player = following;
        lobby.players.insert(
            id,
            Player {
                id,
                name: admitted.name.clone(),
                motion: None,
            },
        );
        let token = token::issue();
        let connection = lobby.connect();
        let mut seat = Seat::new(
            SeatLink::new(token.clone(), admitted.lease.clone()),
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
            .or_else(|| {
                let bot = admitted.profile.is_some_and(temporary::is);
                bot.then(|| ", no account: a temporary profile".to_owned())
            })
            .unwrap_or_default();
        info!(
            "player",
            "{} joined as player {} ({}/{capacity} players{signed_as})",
            admitted.name,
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
