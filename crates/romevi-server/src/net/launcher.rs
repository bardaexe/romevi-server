// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One launcher's lease stream: its requests, opened and answered.
use crate::identity::auth::{KEY_LEN, NONCE_LEN};
use std::sync::atomic::Ordering;

use chacha20poly1305::aead::Aead;
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use romevi_quic::Close;
use romevi_session::{Duplex, Error, VERSION, Wire};
use serde_json::{Value, json};

use crate::app::Hub;
use crate::app::comings::Starting;
use crate::identity::launcher::leases::{LIFE, Owner};
use crate::identity::launcher::seal::{decode, seal};
use crate::net::connection::Link;

/// The longest request taken, in bytes, once opened.
pub(crate) const MAX_REQUEST: usize = 2048;

/// The lease a stream opened, and the profile its ticket proved (none: a launcher that knew
/// the join key).
pub(crate) struct Opened {
    pub(crate) token: String,
    pub(crate) profile: Option<u64>,
}

/// Where one lease stream is.
pub(crate) struct Stream<'a> {
    /// The launcher's key, from its first request: every later one must carry the same.
    peer: Option<[u8; KEY_LEN]>,
    lease: Option<Owner<'a>>,
    /// The profile it was opened for, and its player's name.
    profile: Option<u64>,
    name: Option<String>,
    /// The game its launcher starts for this server, until it joins with a lease of its own.
    starting: Option<Starting>,
    /// The last ping sequence taken.
    sequence: u64,
}

impl Hub {
    /// Whether `profile` (or a player without one) may play here.
    pub(crate) fn authorize_profile(&self, profile: Option<u64>) -> Result<(), Error> {
        if let Some(profile) = profile
            && let Some(accounts) = self.accounts.get()
        {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_secs());
            match accounts.store().is_banned(profile, now) {
                Err(_) => return Err(Error::Ticket),
                Ok(true) => return Err(Error::Banned),
                Ok(false) => {}
            }
        }
        // A development server lets in players without an account too (headless bots).
        if self.account_only.load(Ordering::Acquire)
            && profile.is_none()
            && !self.development.load(Ordering::Acquire)
        {
            return Err(Error::Ticket);
        }
        Ok(())
    }

    /// A launcher's lease stream, from its first line to its end. When the lease ends (closed,
    /// expired, or its stream lost), the game on it is closed with [`Close::Launcher`]: it asks
    /// its launcher to join again.
    pub(crate) fn serve_launcher<S: Duplex>(
        &self,
        wire: Wire<S>,
        first: &str,
        link: &Link,
    ) -> Result<(), Error> {
        let mut opened = None;
        let result = self.lease_stream(wire, first, &mut opened, link);
        link.leased.store(false, Ordering::Release);
        if let Some(opened) = opened {
            self.lease_ended(&opened.token);
        }
        result
    }

    /// The game whose seat was taken on the lease `token` is closed with
    /// [`Close::Launcher`].
    pub(crate) fn lease_ended(&self, token: &str) {
        let connections: Vec<u64> = {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby
                .seats
                .values()
                .filter(|seat| seat.link.launcher.as_deref() == Some(token) && seat.connection != 0)
                .map(|seat| seat.connection)
                .collect()
        };
        for connection in connections {
            self.hang_up(connection, Close::Launcher);
        }
    }
    /// One launcher stream, from its first line (`first`) to its end. Each answer is written
    /// before the next request is read. A refusal is the plain `ERROR launcher` and ends the
    /// stream; so does the end of the stream's lease. `opened` is the lease once it opened;
    /// one opened for a profile counts `link` toward that profile ([`Link::vouch_for`]).
    pub(crate) fn lease_stream<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        first: &str,
        opened: &mut Option<Opened>,
        link: &Link,
    ) -> Result<(), Error> {
        let mut stream = Stream {
            peer: None,
            lease: None,
            profile: None,
            name: None,
            starting: None,
            sequence: 0,
        };
        let mut line = first.to_owned();
        loop {
            let Ok(answer) = self.lease_answer(&line, &mut stream, opened) else {
                return wire.write("ERROR launcher");
            };
            if let Some(Opened {
                profile: Some(profile),
                ..
            }) = opened
            {
                link.vouch_for(&self.vouched, *profile);
            }
            link.leased.store(stream.lease.is_some(), Ordering::Release);
            wire.write(&answer)?;
            if stream.lease.is_none() {
                return Ok(());
            }
            line = wire.read()?;
        }
    }

    /// The sealed answer to one request line; `Err` is a refusal.
    pub(crate) fn lease_answer<'a>(
        &'a self,
        line: &str,
        stream: &mut Stream<'a>,
        opened: &mut Option<Opened>,
    ) -> Result<String, Error> {
        let (theirs, cipher, request) = self.open_launcher(line)?;
        if *stream.peer.get_or_insert(theirs) != theirs {
            return Err(Error::Launcher);
        }
        let reply = match request["op"].as_str() {
            Some("open") if stream.lease.is_none() => self.open_lease(&request, stream, opened)?,
            Some("ping") => {
                let sequence = request["sequence"]
                    .as_u64()
                    .filter(|sequence| *sequence > stream.sequence)
                    .ok_or(Error::Launcher)?;
                let token = &stream.lease.as_ref().ok_or(Error::Launcher)?.token;
                match self.launchers.ping(token) {
                    Ok(()) => {
                        stream.sequence = sequence;
                        let mut reply = json!({ "sequence": sequence, "ttl_ms": ttl_ms() });
                        self.lease_news(token, &mut reply);
                        reply
                    }
                    // The stream stays open: every later ping hears the same.
                    Err(Error::Banned) => banned(),
                    Err(error) => return Err(error),
                }
            }
            Some("wishes") if stream.lease.is_some() => self.wishes_from(&request),
            Some("mods") if stream.lease.is_some() => self.mods_from(&request),
            Some("mods-ready") => {
                let token = &stream.lease.as_ref().ok_or(Error::Launcher)?.token;
                self.mods_ready(token, &request)?
            }
            Some("mods-crashed") if stream.lease.is_some() => {
                self.mod_crashed(&request, stream.profile)
            }
            // The launcher found nothing in the way and starts the game for this server.
            Some("start") if stream.lease.is_some() => {
                if stream.starting.is_none() {
                    let announced = |name| Starting::announced(name, &self.games_starting());
                    stream.starting = stream.name.as_deref().map(announced);
                }
                json!({ "starting": true })
            }
            Some("close") if stream.lease.is_some() => {
                match (stream.starting.take(), &stream.lease) {
                    // Nobody is seated for it: a seat of the same profile is another game's.
                    (Some(starting), _) => starting.closed(&request),
                    (None, Some(lease)) => {
                        self.launcher_closed(&lease.token, stream.profile, &request);
                    }
                    (None, None) => {}
                }
                stream.lease = None;
                json!({ "closed": true })
            }
            _ => return Err(Error::Launcher),
        };
        seal(&cipher, &reply)
    }

    /// What the server wants of players, as last gathered (`world::wishes`).
    fn wishes(&self) -> std::sync::Arc<crate::world::wishes::Told> {
        let told = self.wishes.read().unwrap_or_else(|e| e.into_inner());
        std::sync::Arc::clone(&told)
    }

    /// `wishes`: the page of the server's wishes that starts `at` a place, and where the next one
    /// starts. The mark tells a launcher that reads several pages whether they are of one list. A
    /// lease is neither renewed nor ended by it.
    fn wishes_from(&self, request: &Value) -> Value {
        let told = self.wishes();
        let at = request["at"].as_u64().unwrap_or(0);
        let at = usize::try_from(at).unwrap_or(usize::MAX);
        let (page, next) = romevi_session::permission::page(&told.wishes, at);
        json!({ "mark": told.mark, "wishes": page, "next": next })
    }

    /// `open`: a lease for the ticket's profile, or for a launcher that knows the join key.
    pub(crate) fn open_lease<'a>(
        &'a self,
        request: &Value,
        stream: &mut Stream<'a>,
        opened: &mut Option<Opened>,
    ) -> Result<Value, Error> {
        let ticket = request["ticket"]
            .as_str()
            .filter(|ticket| !ticket.is_empty());
        let allowed = self.signed_in(ticket).and_then(|signed| {
            let profile = signed.as_ref().map(|(profile, ..)| *profile);
            self.authorize_profile(profile).map(|()| signed)
        });
        let signed = match allowed {
            Ok(signed) => signed,
            // Told as such (the launcher says so), and the stream ends with no lease open.
            Err(Error::Banned) => return Ok(banned()),
            Err(error) => return Err(error),
        };
        let profile = signed.as_ref().map(|(profile, ..)| *profile);
        if profile.is_none() {
            let key = request["key"].as_str().unwrap_or_default();
            if self.key.is_empty() || !crate::identity::token::key_matches(&self.key, key) {
                return Err(Error::Launcher);
            }
        }
        let token = self.launchers.issue(profile)?;
        stream.lease = Some(Owner {
            registry: &self.launchers,
            token: token.clone(),
        });
        stream.profile = profile;
        stream.name = signed.map(|(_, name, _)| name);
        *opened = Some(Opened {
            token: token.clone(),
            profile,
        });
        let wishes = self.wishes();
        Ok(json!({
            "lease": token,
            "ttl_ms": ttl_ms(),
            "protocol": VERSION.parse::<u64>().unwrap_or(0),
            "wishes": { "count": wishes.wishes.len(), "mark": wishes.mark },
            "needs_start": wishes.needs_start,
            "mods": self.mods_summary(),
        }))
    }

    /// A request line opened: the launcher's key, the stream's cipher, and the request.
    pub(crate) fn open_launcher(
        &self,
        line: &str,
    ) -> Result<([u8; KEY_LEN], ChaCha20Poly1305, Value), Error> {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let ["LAUNCHER", "1", theirs, nonce, sealed] = fields[..] else {
            return Err(Error::Launcher);
        };
        let theirs: [u8; KEY_LEN] = decode(theirs)?.try_into().map_err(|_| Error::Launcher)?;
        let nonce: [u8; NONCE_LEN] = decode(nonce)?.try_into().map_err(|_| Error::Launcher)?;
        let sealed = decode(sealed)?;
        let cipher = self
            .accounts
            .get()
            .ok_or(Error::Launcher)?
            .launcher_cipher(theirs)?;
        let clear = cipher
            .decrypt(Nonce::from_slice(&nonce), sealed.as_slice())
            .map_err(|_| Error::Launcher)?;
        if clear.len() > MAX_REQUEST {
            return Err(Error::Launcher);
        }
        let request = serde_json::from_slice(&clear).map_err(|_| Error::Launcher)?;
        Ok((theirs, cipher, request))
    }

    /// What the launcher shows on the player's Discord (its discord.rs): the player count, the
    /// slots, and the presence the resources set for the lease's player.
    pub(crate) fn lease_news(&self, token: &str, reply: &mut Value) {
        if let Ok(info) = self.public_info() {
            reply["players"] = info.players.into();
            reply["capacity"] = info.capacity.into();
        }
        if let Some(presence) = self
            .launchers
            .bound(token)
            .and_then(|id| self.presence.lock().ok()?.get(&id.get()).cloned())
        {
            reply["presence"] = presence;
        }
    }
}

/// The lease's life as the launcher is told it.
pub(crate) fn ttl_ms() -> u64 {
    LIFE.as_millis() as u64
}

/// The reply that tells a launcher its account is banned here.
pub(crate) fn banned() -> Value {
    json!({ "error": "banned" })
}
