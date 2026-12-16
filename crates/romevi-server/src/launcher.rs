// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::Shared; use romevi_quic::Close; use romevi_session::{Duplex, Error, PlayerId, Wire}; // B-c stub
use serde_json::Value; use std::{collections::BTreeMap, sync::Mutex, time::Instant}; // B-c stub
struct Lease { expires: Instant, bound: Option<PlayerId>, prompts: bool } // B-c §7.2 Lease
/// What a launcher that shows profile prompts says it has, opening its lease.
pub(crate) const PROFILE_ASK: &str = "profile-ask";
#[derive(Default)] pub(crate) struct Registry(Mutex<BTreeMap<String, Lease>>); // B-c §7.3 Registry
impl Registry { // B-c stub
    pub(super) fn issue(&self, profile: Option<u64>) -> Result<String, Error> { todo!("B-c §7.4 Registry::issue") }
    pub(crate) fn valid(&self, token: &str, profile: Option<u64>) -> bool { todo!("B-c §7.5 valid") }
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
    pub(crate) fn bind(&self, token: &str, id: PlayerId) -> Result<(), Error> { todo!("B-c §7.6 bind") }
} // B-c stub
impl Shared { // B-c stub
    pub(super) fn authorize_profile(&self, profile: Option<u64>) -> Result<(), Error> { todo!("B-c §7.10 authorize_profile") }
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
                .filter(|seat| seat.launcher.as_deref() == Some(token) && seat.connection != 0)
                .map(|seat| seat.connection)
                .collect()
        };
        for connection in connections {
            self.hang_up(connection, Close::Launcher);
        }
    }
    fn lease_stream<S: Duplex>(&self, wire: Wire<S>, first: &str, opened: &mut Option<String>) -> Result<(), Error> { todo!("B-c §7.11 lease_stream") }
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
} // B-c stub
fn hex(bytes: &[u8]) -> String { todo!("B-c §7.14 hex") }
fn decode(text: &str) -> Result<Vec<u8>, Error> { todo!("B-c §7.15 decode") }
#[cfg(test)] mod tests { // B-c stub
    use super::*; use chacha20poly1305::{aead::Aead, ChaCha20Poly1305, Nonce}; // B-c stub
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
    #[test] // B-c stub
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
} // B-c stub
