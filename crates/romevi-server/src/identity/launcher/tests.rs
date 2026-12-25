// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

mod shared_address;

use super::leases::*;
use super::seal::*;
use super::*;
use std::time::{Duration, Instant};

use chacha20poly1305::{ChaCha20Poly1305, Nonce, aead::Aead};
use romevi_session::{Error, PlayerId};
use serde_json::{Value, json};

use romevi_session::VERSION;
fn account_server(store: crate::store::accounts::Store) -> crate::Server {
    let server = crate::Server::bind_accounts(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 2,
        key: String::new(),
    })
    .unwrap();
    server.set_accounts(
        crate::identity::auth::Auth::new(store, crate::identity::auth::portal::testing::keys())
            .unwrap(),
    );
    server
}
#[test]
fn a_ping_tells_the_launcher_the_count_and_its_players_presence() {
    let server = account_server(crate::store::accounts::Store::in_memory());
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
    stream: std::io::BufReader<Box<dyn ByteStream>>,
    _connection: Option<romevi_quic::Connection>,
}
/// What a lease's stream is carried on: a QUIC stream, or a test's in-memory one.
trait ByteStream: std::io::Read + std::io::Write + Send {}
impl<T: std::io::Read + std::io::Write + Send> ByteStream for T {}
impl LeaseClient {
    fn connect(address: std::net::SocketAddr, server_key: &str, seed: u8) -> Self {
        // The launcher's QUIC connection to the server, and its lease's stream.
        let connection = romevi_link::connect(address, romevi_quic::Trust::Loopback).unwrap();
        let stream = connection.open_bi(None).unwrap();
        Self::over(Box::new(stream), Some(connection), server_key, seed)
    }
    fn over(
        stream: Box<dyn ByteStream>,
        connection: Option<romevi_quic::Connection>,
        server_key: &str,
        seed: u8,
    ) -> Self {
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
    use crate::portal::profiles::{Call, POLL_EVERY, Source};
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
    let store = crate::store::accounts::Store::in_memory();
    let profile = store.sign_in("player-account", "player_one", 1).unwrap();
    let expiry = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 60;
    let ticket = crate::identity::ticket::Key::stored_in(&store)
        .unwrap()
        .issue(profile.id, expiry);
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
    let opened = old.call(serde_json::json!({ "op": "open", "role": "guest", "ticket": ticket }));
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
            known: Default::default(),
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
    let store = crate::store::accounts::Store::in_memory();
    let key = crate::identity::ticket::Key::stored_in(&store).unwrap();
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
fn at_most_a_lease_a_player_lives_at_once() {
    let registry = Registry::default();
    let most = romevi_session::PLAYER_CEILING as u64;
    let tokens: Vec<String> = (0..most)
        .map(|n| registry.issue(Some(n)).unwrap())
        .collect();
    assert!(matches!(
        registry.issue(Some(most + 1)),
        Err(Error::Launcher)
    ));
    // An expired one no longer counts.
    set_expiry(&registry, &tokens[0], a_second_ago());
    assert!(registry.issue(Some(most + 1)).is_ok());
    assert!(matches!(
        registry.issue(Some(most + 2)),
        Err(Error::Launcher)
    ));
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
    let reason = crate::store::bans::Reason::parse("cheating").unwrap();
    accounts
        .store()
        .ban_account(profile, 0, &reason, 1, None)
        .unwrap();
    let key = accounts.public_key();
    server.serve_in_background();
    let mut launcher = LeaseClient::connect(server.local_addr().unwrap(), &key, 4);
    let reply = launcher.call(json!({ "op": "open", "ticket": ticket }));
    assert_eq!(reply, json!({ "error": "banned" }));
    assert!(server.shared.launchers.0.lock().unwrap().is_empty());
}

/// A launcher's stream on `link`, in memory, served on a thread of its own.
fn lease_on(
    server: &crate::Server,
    link: &std::sync::Arc<crate::net::connection::Link>,
    seed: u8,
) -> (LeaseClient, std::thread::JoinHandle<Result<(), Error>>) {
    let key = server.shared.accounts.get().unwrap().public_key();
    let (ours, theirs) = romevi_link::memory::pipe();
    let (shared, link) = (
        std::sync::Arc::clone(&server.shared),
        std::sync::Arc::clone(link),
    );
    let side =
        std::thread::spawn(move || shared.serve_wire(romevi_session::Wire::over(theirs)?, &link));
    (LeaseClient::over(Box::new(ours), None, &key, seed), side)
}

#[test]
fn a_lease_for_a_profile_counts_its_connection_toward_the_profile() {
    let (server, players) = players_server(&["signed"]);
    let (profile, ticket) = players[0].clone();
    let link = std::sync::Arc::new(crate::net::connection::Link::new(None));
    let (mut launcher, _side) = lease_on(&server, &link, 5);
    assert!(!link.vouched());
    let opened = launcher.call(json!({ "op": "open", "ticket": ticket }));
    assert!(opened["lease"].is_string(), "{opened}");
    assert!(link.vouched());
    assert_eq!(server.shared.vouched.held(profile), 1);
    launcher.call(json!({ "op": "ping", "sequence": 1 }));
    assert_eq!(server.shared.vouched.held(profile), 1, "once a connection");
}

#[test]
fn a_lease_without_a_profile_leaves_its_connection_counted_by_address() {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 2,
        key: "a-key-of-sixteen".into(),
    })
    .unwrap();
    server.set_accounts(
        crate::identity::auth::Auth::new(
            crate::store::accounts::Store::in_memory(),
            crate::identity::auth::portal::testing::keys(),
        )
        .unwrap(),
    );
    let link = std::sync::Arc::new(crate::net::connection::Link::new(None));
    let (mut launcher, _side) = lease_on(&server, &link, 6);
    let opened = launcher.call(json!({ "op": "open", "key": "a-key-of-sixteen" }));
    assert!(opened["lease"].is_string(), "{opened}");
    assert!(!link.vouched());
}
