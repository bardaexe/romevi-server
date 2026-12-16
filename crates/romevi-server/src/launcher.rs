// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The launcher's lease: while a player plays, their launcher keeps a lease open on an encrypted
//! stream of its own and renews it. The game joins with the lease (`JOIN ... <ticket> <lease>`);
//! when the lease ends (closed, expired, its stream lost, or the account banned) the game on it
//! is closed with [`Close::Launcher`] and asks its launcher to join again.
//!
//! Each request is `LAUNCHER 1 <launcher key> <nonce> <sealed JSON>` and each answer
//! `LEASE <nonce> <sealed JSON>` or `ERROR launcher`, sealed with a key derived as for `AUTH`
//! (info `romevi-launcher-presence-1`).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use chacha20poly1305::aead::Aead;
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use romevi_quic::Close;
use romevi_session::{Duplex, Error, PlayerId, VERSION, Wire};
use serde_json::{Value, json};

use crate::app::Hub;

/// How long a lease holds after it opened or was last renewed (the launcher pings every 2 s).
const LIFE: Duration = Duration::from_secs(8);
/// The most leases live at once.
const MAX_LEASES: usize = 128;
/// What every lease token starts with (`JOIN` tells a lease from a ticket by it).
const TOKEN_FORM: &str = "l1.";
/// The longest request taken, in bytes, once opened.
const MAX_REQUEST: usize = 2048;
/// The longest hex field taken.
const MAX_HEX: usize = 6144;

struct Lease {
    /// The profile it was opened for; none for a launcher without a ticket.
    profile: Option<u64>,
    expires: Instant,
    /// The player its game joined as.
    bound: Option<PlayerId>,
    /// The account was banned since it opened.
    banned: bool,
    /// Its launcher shows profile prompts.
    prompts: bool,
}

impl Lease {
    /// A new lease for `profile`, not yet bound, with no prompts.
    fn new(profile: Option<u64>, expires: Instant) -> Self {
        Self {
            profile,
            expires,
            bound: None,
            banned: false,
            prompts: false,
        }
    }

    fn live(&self, now: Instant) -> bool {
        !self.banned && self.expires > now
    }
}

/// What a launcher that shows profile prompts says it has, opening its lease.
pub(crate) const PROFILE_ASK: &str = "profile-ask";

/// The leases, by token.
#[derive(Default)]
pub(crate) struct Registry(Mutex<BTreeMap<String, Lease>>);

impl Registry {
    /// A new lease for `profile`, live for [`LIFE`].
    pub(super) fn issue(&self, profile: Option<u64>) -> Result<String, Error> {
        let mut leases = self.leases()?;
        let now = Instant::now();
        leases.retain(|_, lease| lease.expires > now);
        let room = leases.len() < MAX_LEASES;
        let token = room
            .then(random::<32>)
            .transpose()?
            .map(|secret| format!("{TOKEN_FORM}{}", hex(&secret)))
            .ok_or(Error::Launcher)?;
        leases.insert(token.clone(), Lease::new(profile, now + LIFE));
        Ok(token)
    }

    /// The leases, locked (a poisoned lock refuses, as the launcher's own failure).
    fn leases(&self) -> Result<std::sync::MutexGuard<'_, BTreeMap<String, Lease>>, Error> {
        self.0.lock().map_err(|_| Error::Launcher)
    }

    /// Whether the lease `token` is live and was opened for exactly `profile`.
    pub(crate) fn valid(&self, token: &str, profile: Option<u64>) -> bool {
        self.0.lock().is_ok_and(|leases| {
            leases
                .get(token)
                .is_some_and(|lease| lease.live(Instant::now()) && lease.profile == profile)
        })
    }

    /// The lease's launcher shows profile prompts.
    fn allow_prompts(&self, token: &str) {
        if let Ok(mut leases) = self.0.lock()
            && let Some(lease) = leases.get_mut(token)
        {
            lease.prompts = true;
        }
    }
    /// Whether the launcher holding the lease `token` shows profile prompts.
    pub(crate) fn prompts(&self, token: &str) -> bool {
        self.0.lock().is_ok_and(|leases| {
            leases
                .get(token)
                .is_some_and(|lease| lease.prompts && lease.expires > Instant::now())
        })
    }
    /// The player the lease's game joined as, once it did.
    fn bound(&self, token: &str) -> Option<PlayerId> {
        self.0.lock().ok()?.get(token)?.bound
    }
    /// The lease's game joined as `id`: one game a lease.
    pub(crate) fn bind(&self, token: &str, id: PlayerId) -> Result<(), Error> {
        let mut leases = self.0.lock().map_err(|_| Error::Launcher)?;
        match leases.get_mut(token) {
            Some(lease) if lease.live(Instant::now()) && lease.bound.is_none() => {
                lease.bound = Some(id);
                Ok(())
            }
            _ => Err(Error::Launcher),
        }
    }

    /// Renew the lease `token` for another [`LIFE`].
    fn ping(&self, token: &str) -> Result<(), Error> {
        let now = Instant::now();
        match self.leases()?.get_mut(token) {
            Some(lease) if lease.expires <= now => Err(Error::Launcher),
            Some(lease) if lease.banned => Err(Error::Banned),
            Some(lease) => {
                lease.expires = now + LIFE;
                Ok(())
            }
            None => Err(Error::Launcher),
        }
    }

    /// The account `profile` was banned: its leases end now, and their next ping hears why.
    pub(crate) fn revoke_profile(&self, profile: u64) {
        match self.0.lock() {
            Ok(mut leases) => leases
                .values_mut()
                .filter(|lease| lease.profile == Some(profile))
                .for_each(|lease| lease.banned = true),
            Err(error) => {
                warn!(
                    "admin",
                    "revoking a banned player's launcher session failed: {error}"
                );
            }
        }
    }
}

/// A lease stream's hold on its lease: dropped (the stream closed the lease, ended, failed or
/// was refused), the lease is gone at once.
struct Owner<'a> {
    registry: &'a Registry,
    token: String,
}

impl Drop for Owner<'_> {
    fn drop(&mut self) {
        match self.registry.0.lock() {
            Ok(mut leases) => {
                leases.remove(&self.token);
            }
            Err(error) => debug!("player", "cleaning up launcher sessions failed: {error}"),
        }
    }
}

/// Where one lease stream is.
struct Stream<'a> {
    /// The launcher's key, from its first request: every later one must carry the same.
    peer: Option<[u8; 32]>,
    lease: Option<Owner<'a>>,
    /// The last ping sequence taken.
    sequence: u64,
}

impl Hub {
    /// Whether `profile` (or a player without one) may play here.
    pub(super) fn authorize_profile(&self, profile: Option<u64>) -> Result<(), Error> {
        if let Some(profile) = profile
            && let Some(accounts) = self.accounts.get()
        {
            match accounts.store().is_banned(profile) {
                Err(_) => return Err(Error::Ticket),
                Ok(true) => return Err(Error::Banned),
                Ok(false) => {}
            }
        }
        if self.account_only.load(Ordering::Acquire) && profile.is_none() {
            return Err(Error::Ticket);
        }
        Ok(())
    }

    /// A launcher's lease stream, from its first line to its end. When the lease ends (closed,
    /// expired, or its stream lost), the game on it is closed with [`Close::Launcher`]: it asks
    /// its launcher to join again.
    pub(super) fn serve_launcher<S: Duplex>(
        &self,
        wire: Wire<S>,
        first: &str,
    ) -> Result<(), Error> {
        let mut opened = None;
        let result = self.lease_stream(wire, first, &mut opened);
        if let Some(token) = opened {
            self.lease_ended(&token);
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
    /// stream; so does the end of the stream's lease. `opened` is the lease once it opened.
    fn lease_stream<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        first: &str,
        opened: &mut Option<String>,
    ) -> Result<(), Error> {
        let mut stream = Stream {
            peer: None,
            lease: None,
            sequence: 0,
        };
        let mut line = first.to_owned();
        loop {
            let Ok(answer) = self.lease_answer(&line, &mut stream, opened) else {
                return wire.write("ERROR launcher");
            };
            wire.write(&answer)?;
            if stream.lease.is_none() {
                return Ok(());
            }
            line = wire.read()?;
        }
    }

    /// The sealed answer to one request line; `Err` is a refusal.
    fn lease_answer<'a>(
        &'a self,
        line: &str,
        stream: &mut Stream<'a>,
        opened: &mut Option<String>,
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
            Some("close") if stream.lease.is_some() => {
                stream.lease = None;
                json!({ "closed": true })
            }
            _ => return Err(Error::Launcher),
        };
        seal(&cipher, &reply)
    }

    /// `open`: a lease for the ticket's profile, or for a launcher that knows the join key.
    fn open_lease<'a>(
        &'a self,
        request: &Value,
        stream: &mut Stream<'a>,
        opened: &mut Option<String>,
    ) -> Result<Value, Error> {
        let ticket = request["ticket"]
            .as_str()
            .filter(|ticket| !ticket.is_empty());
        let allowed = self.signed_in(ticket).and_then(|signed| {
            let profile = signed.map(|(profile, ..)| profile);
            self.authorize_profile(profile).map(|()| profile)
        });
        let profile = match allowed {
            Ok(profile) => profile,
            // Told as such (the launcher says so), and the stream ends with no lease open.
            Err(Error::Banned) => return Ok(banned()),
            Err(error) => return Err(error),
        };
        if profile.is_none() {
            let key = request["key"].as_str().unwrap_or_default();
            if self.key.is_empty() || !crate::token::key_matches(&self.key, key) {
                return Err(Error::Launcher);
            }
        }
        let token = self.launchers.issue(profile)?;
        stream.lease = Some(Owner {
            registry: &self.launchers,
            token: token.clone(),
        });
        let features = request["features"].as_array();
        if features.is_some_and(|list| list.iter().any(|f| f.as_str() == Some(PROFILE_ASK))) {
            self.launchers.allow_prompts(&token);
        }
        *opened = Some(token.clone());
        Ok(json!({
            "lease": token,
            "ttl_ms": ttl_ms(),
            "protocol": VERSION.parse::<u64>().unwrap_or(0),
        }))
    }

    /// A request line opened: the launcher's key, the stream's cipher, and the request.
    fn open_launcher(&self, line: &str) -> Result<([u8; 32], ChaCha20Poly1305, Value), Error> {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let ["LAUNCHER", "1", theirs, nonce, sealed] = fields[..] else {
            return Err(Error::Launcher);
        };
        let theirs: [u8; 32] = decode(theirs)?.try_into().map_err(|_| Error::Launcher)?;
        let nonce: [u8; 12] = decode(nonce)?.try_into().map_err(|_| Error::Launcher)?;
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
    /// slots, and the presence the resources set for the lease's player. For a launcher that
    /// shows profile prompts, the portal's requests its player is being asked about now
    /// (`profile_asks`, ids it reads from the portal); none listed: none open.
    fn lease_news(&self, token: &str, reply: &mut Value) {
        if let Some(player) = self.launchers.bound(token)
            && self.launchers.prompts(token)
        {
            let asks = self.profiles.asks_for(player.get());
            if !asks.is_empty() {
                reply["profile_asks"] = asks.into();
            }
        }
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
fn ttl_ms() -> u64 {
    LIFE.as_millis() as u64
}

/// The reply that tells a launcher its account is banned here.
fn banned() -> Value {
    json!({ "error": "banned" })
}

/// `reply` sealed under a fresh nonce: the `LEASE` line.
fn seal(cipher: &ChaCha20Poly1305, reply: &Value) -> Result<String, Error> {
    let text = serde_json::to_vec(reply).map_err(|_| Error::Launcher)?;
    let nonce = random::<12>()?;
    cipher
        .encrypt(&Nonce::from(nonce), text.as_slice())
        .map(|sealed| format!("LEASE {} {}", hex(&nonce), hex(&sealed)))
        .map_err(|_| Error::Launcher)
}

/// `N` bytes from the operating system's random source.
fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|_| Error::Launcher)?;
    Ok(bytes)
}

/// Lowercase hex.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Hex (either case) to bytes.
fn decode(text: &str) -> Result<Vec<u8>, Error> {
    if text.len() > MAX_HEX || !text.len().is_multiple_of(2) {
        return Err(Error::Launcher);
    }
    let (pairs, _) = text.as_bytes().as_chunks::<2>();
    pairs
        .iter()
        .map(|&[high, low]| {
            let (high, low) = digit(high).zip(digit(low)).ok_or(Error::Launcher)?;
            Ok((high << 4) | low)
        })
        .collect()
}

fn digit(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).map(|value| value as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::VERSION;
    fn account_server(store: crate::accounts::Store) -> crate::Server {
        let server = crate::Server::bind_accounts(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 2,
            key: String::new(),
        })
        .unwrap();
        server.set_accounts(
            crate::auth::Auth::new(store, crate::auth::portal::testing::keys()).unwrap(),
        );
        server
    }
    #[test]
    fn a_ping_tells_the_launcher_the_count_and_its_players_presence() {
        let server = account_server(crate::accounts::Store::in_memory());
        let token = server.shared.launchers.issue(Some(7)).unwrap();
        let presence = serde_json::json!({ "state": "Downtown" });
        server
            .shared
            .presence
            .lock()
            .unwrap()
            .insert(4, presence.clone());
        // Before its game joined: the count only.
        let mut reply = serde_json::json!({ "sequence": 1 });
        server.shared.lease_news(&token, &mut reply);
        assert_eq!(
            reply,
            serde_json::json!({ "sequence": 1, "players": 0, "capacity": 2 })
        );
        // Joined as player 4: its presence too, and no one else's.
        server
            .shared
            .launchers
            .bind(&token, PlayerId::new(4))
            .unwrap();
        server.shared.lease_news(&token, &mut reply);
        assert_eq!(reply["presence"], presence);
        let other = server.shared.launchers.issue(Some(8)).unwrap();
        server
            .shared
            .launchers
            .bind(&other, PlayerId::new(5))
            .unwrap();
        let mut reply = serde_json::json!({});
        server.shared.lease_news(&other, &mut reply);
        assert!(reply.get("presence").is_none());
    }
    /// A launcher's end of a lease, as the launcher (romevi-client `online.rs`) speaks it: a new
    /// X25519 key, HKDF-SHA256 (salt: its key, then the server's) to one ChaCha20-Poly1305 key.
    struct LeaseClient {
        ours: [u8; 32],
        cipher: ChaCha20Poly1305,
        stream: std::io::BufReader<romevi_quic::Stream>,
        _connection: romevi_quic::Connection,
    }
    impl LeaseClient {
        fn connect(address: std::net::SocketAddr, server_key: &str, seed: u8) -> Self {
            use chacha20poly1305::KeyInit;
            let secret = x25519_dalek::StaticSecret::from([seed; 32]);
            let ours = x25519_dalek::PublicKey::from(&secret).to_bytes();
            let theirs: [u8; 32] = decode(server_key).unwrap().try_into().unwrap();
            let shared = secret.diffie_hellman(&x25519_dalek::PublicKey::from(theirs));
            let mut salt = ours.to_vec();
            salt.extend_from_slice(&theirs);
            let mut key = [0; 32];
            hkdf::Hkdf::<sha2::Sha256>::new(Some(&salt), shared.as_bytes())
                .expand(b"romevi-launcher-presence-1", &mut key)
                .unwrap();
            // The launcher's QUIC connection to the server, and its lease's stream.
            let connection =
                romevi_session::connect(address, romevi_quic::Trust::Loopback).unwrap();
            let stream = connection.open_bi(None).unwrap();
            Self {
                ours,
                cipher: ChaCha20Poly1305::new(&key.into()),
                stream: std::io::BufReader::new(stream),
                _connection: connection,
            }
        }
        fn call(&mut self, request: Value) -> Value {
            use std::io::{BufRead, Write};
            let nonce = [9u8; 12];
            let body = self
                .cipher
                .encrypt(Nonce::from_slice(&nonce), request.to_string().as_bytes())
                .unwrap();
            let frame = format!(
                "LAUNCHER 1 {} {} {}\n",
                hex(&self.ours),
                hex(&nonce),
                hex(&body)
            );
            self.stream.get_mut().write_all(frame.as_bytes()).unwrap();
            let mut answer = String::new();
            self.stream.read_line(&mut answer).unwrap();
            let fields: Vec<&str> = answer.trim_end().split(' ').collect();
            assert_eq!(fields[0], "LEASE", "{answer}");
            let clear = self
                .cipher
                .decrypt(
                    Nonce::from_slice(&decode(fields[1]).unwrap()),
                    decode(fields[2]).unwrap().as_slice(),
                )
                .unwrap();
            serde_json::from_slice(&clear).unwrap()
        }
    }
    #[test]
    fn a_launcher_that_shows_prompts_hears_its_players_profile_asks() {
        use crate::portal::PortalError;
        use crate::profiles::{Call, POLL_EVERY, Source};
        /// The portal: every call opens request `aa-<account>`, and every poll says it is done.
        struct Portal;
        impl Source for Portal {
            fn ask(&self, account: &str, _: &[String], prompt: bool) -> Result<Value, PortalError> {
                assert!(prompt);
                Ok(serde_json::json!({ "profile": {}, "request":
                    { "id": format!("aa-{account}"), "fields": ["nickname"], "expires_in": 120 } }))
            }
            fn poll(&self, ids: &[String]) -> Result<Value, PortalError> {
                let done: Vec<Value> = ids
                    .iter()
                    .map(|id| serde_json::json!({ "id": id, "status": "done", "profile": {} }))
                    .collect();
                Ok(serde_json::json!({ "requests": done }))
            }
        }
        let store = crate::accounts::Store::in_memory();
        let profile = store.sign_in("player-account", "player_one", 1).unwrap();
        let expiry = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 60;
        let ticket = store.ticket_key().unwrap().issue(profile.id, expiry);
        let server = account_server(store);
        let key = server.shared.accounts.get().unwrap().public_key();
        server.serve_in_background();
        let address = server.local_addr().unwrap();

        // A new launcher says it shows prompts; an older one says nothing of it.
        let mut new = LeaseClient::connect(address, &key, 1);
        let opened = new.call(serde_json::json!({ "op": "open", "role": "guest",
            "ticket": ticket, "features": [PROFILE_ASK] }));
        let new_token = opened["lease"].as_str().unwrap().to_owned();
        let mut old = LeaseClient::connect(address, &key, 2);
        let opened =
            old.call(serde_json::json!({ "op": "open", "role": "guest", "ticket": ticket }));
        let old_token = opened["lease"].as_str().unwrap().to_owned();
        assert!(server.shared.launchers.prompts(&new_token));
        assert!(!server.shared.launchers.prompts(&old_token));
        server
            .shared
            .launchers
            .bind(&new_token, PlayerId::new(4))
            .unwrap();
        server
            .shared
            .launchers
            .bind(&old_token, PlayerId::new(5))
            .unwrap();

        // Players 4 and 5 are each being asked.
        let profiles = &server.shared.profiles;
        profiles.go_online();
        for player in [4, 5] {
            profiles.ask(Call {
                player,
                id: player,
                fields: vec!["nickname".into()],
                account: Some(format!("{player}")),
                prompt: true,
            });
        }
        let start = Instant::now();
        profiles.step(&Portal, start);
        // Each launcher hears its own player's request, and only one that shows prompts.
        let ping = new.call(serde_json::json!({ "op": "ping", "sequence": 1 }));
        assert_eq!(ping["profile_asks"], serde_json::json!(["aa-4"]), "{ping}");
        let ping = old.call(serde_json::json!({ "op": "ping", "sequence": 1 }));
        assert!(ping.get("profile_asks").is_none(), "{ping}");
        // Settled: no longer listed.
        profiles.step(&Portal, start + POLL_EVERY);
        assert_eq!(profiles.take_done().len(), 2);
        let ping = new.call(serde_json::json!({ "op": "ping", "sequence": 2 }));
        assert!(ping.get("profile_asks").is_none(), "{ping}");
        assert_eq!(ping["sequence"], 2);
        new.call(serde_json::json!({ "op": "close" }));
        old.call(serde_json::json!({ "op": "close" }));
    }

    impl LeaseClient {
        /// The answer line to `request` as it came, sealed or not.
        fn raw(&mut self, request: Value) -> String {
            use std::io::{BufRead, Write};
            let nonce = [5u8; 12];
            let body = self
                .cipher
                .encrypt(Nonce::from_slice(&nonce), request.to_string().as_bytes())
                .unwrap();
            let frame = format!(
                "LAUNCHER 1 {} {} {}\n",
                hex(&self.ours),
                hex(&nonce),
                hex(&body)
            );
            self.stream.get_mut().write_all(frame.as_bytes()).unwrap();
            let mut answer = String::new();
            self.stream.read_line(&mut answer).unwrap();
            answer.trim_end().to_owned()
        }
    }

    /// An account server with one signed-in profile for each name: its id and a ticket.
    fn players_server(names: &[&str]) -> (crate::Server, Vec<(u64, String)>) {
        let store = crate::accounts::Store::in_memory();
        let key = store.ticket_key().unwrap();
        let players = names
            .iter()
            .map(|name| {
                let profile = store.sign_in(&format!("account-{name}"), name, 1).unwrap();
                (profile.id, key.issue(profile.id, u64::MAX / 2))
            })
            .collect();
        (account_server(store), players)
    }

    fn set_expiry(registry: &Registry, token: &str, expires: Instant) {
        registry.0.lock().unwrap().get_mut(token).unwrap().expires = expires;
    }

    fn a_second_ago() -> Instant {
        Instant::now()
            .checked_sub(Duration::from_secs(1))
            .expect("a clock a second old")
    }

    #[test]
    fn a_ban_ends_that_accounts_leases_only() {
        let registry = Registry::default();
        let (seven, eight) = (
            registry.issue(Some(7)).unwrap(),
            registry.issue(Some(8)).unwrap(),
        );
        registry.revoke_profile(7);
        assert!(!registry.valid(&seven, Some(7)));
        assert!(matches!(registry.ping(&seven), Err(Error::Banned)));
        assert!(registry.valid(&eight, Some(8)));
        assert!(registry.ping(&eight).is_ok());
    }

    #[test]
    fn account_access_needs_a_real_profile_and_a_live_lease() {
        let (server, players) = players_server(&["testplayer"]);
        let shared = &server.shared;
        let (profile, ticket) = &players[0];
        assert!(matches!(
            shared.join(&format!("JOIN {VERSION} guest testplayer -")),
            Err(Error::Ticket)
        ));
        assert!(matches!(
            shared.join(&format!("JOIN {VERSION} guest testplayer - {ticket}")),
            Err(Error::Launcher)
        ));
        assert!(shared.authorize_profile(Some(*profile)).is_ok());
        assert!(matches!(shared.authorize_profile(None), Err(Error::Ticket)));
        let lease = shared.launchers.issue(Some(*profile)).unwrap();
        // Joined, and the game's stream gone at once (the member dropped).
        let _ = shared
            .join(&format!(
                "JOIN {VERSION} guest testplayer - {ticket} {lease}"
            ))
            .expect("joined with a ticket and a lease");
        shared.launchers.0.lock().unwrap().remove(&lease);
        let lease = shared.launchers.issue(Some(*profile)).unwrap();
        assert!(
            shared
                .join(&format!(
                    "JOIN {VERSION} guest testplayer - {ticket} {lease}"
                ))
                .is_ok()
        );
    }

    #[test]
    fn a_game_whose_lease_ended_joins_again_with_a_new_one() {
        let (server, players) = players_server(&["returning"]);
        server.require_launcher();
        let shared = &server.shared;
        let (profile, ticket) = &players[0];
        let lease = shared.launchers.issue(Some(*profile)).unwrap();
        // Joined, and the game's stream gone at once (the member dropped).
        let (_, token) = shared
            .join(&format!(
                "JOIN {VERSION} guest returning - {ticket} {lease}"
            ))
            .expect("joined");
        shared.launchers.0.lock().unwrap().remove(&lease);
        assert!(matches!(
            shared.resume(&format!("RESUME {VERSION} {token}")),
            Err(Error::Key)
        ));
        let lease = shared.launchers.issue(Some(*profile)).unwrap();
        assert!(
            shared
                .join(&format!(
                    "JOIN {VERSION} guest returning - {ticket} {lease}"
                ))
                .is_ok()
        );
    }

    #[test]
    fn every_player_joins_alike_and_no_one_hosts() {
        let names = ["first", "second"];
        let (server, players) = players_server(&names);
        let shared = &server.shared;
        let leases: Vec<String> = players
            .iter()
            .map(|(profile, _)| shared.launchers.issue(Some(*profile)).unwrap())
            .collect();
        assert!(matches!(
            shared.join(&format!(
                "JOIN {VERSION} host first - {} {}",
                players[0].1, leases[0]
            )),
            Err(Error::BadFrame)
        ));
        let members: Vec<_> = names
            .iter()
            .zip(&players)
            .zip(&leases)
            .map(|((name, (_, ticket)), lease)| {
                shared
                    .join(&format!("JOIN {VERSION} guest {name} - {ticket} {lease}"))
                    .expect("joined as a guest")
                    .0
            })
            .collect();
        assert_ne!(members[0].id, members[1].id);
    }

    #[test]
    fn a_lease_is_bound_to_its_profile() {
        let registry = Registry::default();
        let token = registry.issue(Some(7)).unwrap();
        assert!(token.starts_with("l1."));
        assert_eq!(token.len(), 3 + 64);
        assert!(registry.valid(&token, Some(7)));
        assert!(!registry.valid(&token, Some(8)));
        assert!(!registry.valid(&token, None));
        let anonymous = registry.issue(None).unwrap();
        assert!(registry.valid(&anonymous, None));
        assert!(!registry.valid(&anonymous, Some(7)));
        assert!(!registry.valid("l1.unknown", None));
    }

    #[test]
    fn a_closed_launchers_lease_is_gone() {
        let registry = Registry::default();
        let token = registry.issue(Some(7)).unwrap();
        let owner = Owner {
            registry: &registry,
            token: token.clone(),
        };
        assert!(registry.valid(&token, Some(7)));
        drop(owner);
        assert!(!registry.valid(&token, Some(7)));
        assert!(registry.0.lock().unwrap().is_empty());
    }

    #[test]
    fn an_expired_lease_cannot_be_renewed() {
        let registry = Registry::default();
        let token = registry.issue(Some(7)).unwrap();
        assert!(registry.ping(&token).is_ok());
        set_expiry(&registry, &token, a_second_ago());
        assert!(!registry.valid(&token, Some(7)));
        assert!(matches!(registry.ping(&token), Err(Error::Launcher)));
        assert!(matches!(
            registry.bind(&token, PlayerId::new(1)),
            Err(Error::Launcher)
        ));
    }

    #[test]
    fn at_most_128_leases_live_at_once() {
        let registry = Registry::default();
        let tokens: Vec<String> = (0..128).map(|n| registry.issue(Some(n)).unwrap()).collect();
        assert!(matches!(registry.issue(Some(999)), Err(Error::Launcher)));
        // An expired one no longer counts.
        set_expiry(&registry, &tokens[0], a_second_ago());
        assert!(registry.issue(Some(999)).is_ok());
        assert!(matches!(registry.issue(Some(1000)), Err(Error::Launcher)));
    }

    #[test]
    fn a_lease_carries_one_game() {
        let registry = Registry::default();
        let token = registry.issue(Some(7)).unwrap();
        assert!(registry.bind(&token, PlayerId::new(4)).is_ok());
        assert!(matches!(
            registry.bind(&token, PlayerId::new(5)),
            Err(Error::Launcher)
        ));
        assert_eq!(registry.bound(&token), Some(PlayerId::new(4)));
        assert!(matches!(
            registry.bind("l1.unknown", PlayerId::new(6)),
            Err(Error::Launcher)
        ));
    }

    #[test]
    fn hex_reads_back_in_either_case_and_bad_hex_is_refused() {
        assert_eq!(hex(&[0, 0xab, 0x7f]), "00ab7f");
        assert_eq!(decode("00AB7f").unwrap(), [0, 0xab, 0x7f]);
        for bad in ["0", "zz", "é", &"00".repeat(3073)] {
            assert!(matches!(decode(bad), Err(Error::Launcher)), "{bad}");
        }
        assert_eq!(decode(&"00".repeat(3072)).unwrap().len(), 3072);
    }

    #[test]
    fn a_ping_must_count_up_or_the_stream_ends() {
        let (server, players) = players_server(&["pinger"]);
        let (profile, ticket) = players[0].clone();
        let key = server.shared.accounts.get().unwrap().public_key();
        server.serve_in_background();
        let mut launcher = LeaseClient::connect(server.local_addr().unwrap(), &key, 3);
        let opened = launcher.call(json!({ "op": "open", "ticket": ticket }));
        assert_eq!(opened["ttl_ms"], 8000);
        assert_eq!(opened["protocol"], VERSION.parse::<u64>().unwrap());
        let token = opened["lease"].as_str().unwrap().to_owned();
        assert!(server.shared.launchers.valid(&token, Some(profile)));
        let ping = launcher.call(json!({ "op": "ping", "sequence": 1 }));
        assert_eq!(ping["sequence"], 1);
        assert_eq!(ping["ttl_ms"], 8000);
        assert_eq!(
            launcher.raw(json!({ "op": "ping", "sequence": 1 })),
            "ERROR launcher"
        );
        // The stream ended, and its lease with it.
        let until = Instant::now() + Duration::from_secs(2);
        while server.shared.launchers.valid(&token, Some(profile)) {
            assert!(Instant::now() < until, "the lease outlived its stream");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_banned_accounts_launcher_is_told_so() {
        let (server, players) = players_server(&["outlaw"]);
        let (profile, ticket) = players[0].clone();
        let accounts = server.shared.accounts.get().unwrap();
        let reason = crate::accounts::moderation::Reason::parse("cheating").unwrap();
        accounts
            .store()
            .ban_account(profile, 0, &reason, 1)
            .unwrap();
        let key = accounts.public_key();
        server.serve_in_background();
        let mut launcher = LeaseClient::connect(server.local_addr().unwrap(), &key, 4);
        let reply = launcher.call(json!({ "op": "open", "ticket": ticket }));
        assert_eq!(reply, json!({ "error": "banned" }));
        assert!(server.shared.launchers.0.lock().unwrap().is_empty());
    }
}
