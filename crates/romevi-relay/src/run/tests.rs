// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A whole relay on loopback, linked by game servers' endpoints.

use super::*;
use crate::{flows::FlowLimits, link::dial};
use romevi_quic::{Config, Identity};

/// The longest anything here may take: a bound, never a wait.
const WITHIN: Duration = Duration::from_secs(10);

fn settings(secret: &Secret) -> RelaySettings {
    RelaySettings {
        players: "127.0.0.1:0".parse().unwrap(),
        link: "127.0.0.1:0".parse().unwrap(),
        secret: secret.clone(),
        public: Some("play.example.com:46060".to_owned()),
        limits: FlowLimits::default(),
        verbosity: log::Level::Info,
    }
}

fn game_server(seed: u8) -> Endpoint {
    let identity = Identity::from_seed(&[seed; 32]).unwrap();
    Endpoint::server("127.0.0.1:0".parse().unwrap(), &identity, Config::server()).unwrap()
}

#[test]
fn a_second_link_replaces_the_first() {
    let secret = Secret::generate();
    let relay = Relay::start(&settings(&secret)).unwrap();
    let link = relay.link_address().unwrap();
    let first_server = game_server(1);
    let first = dial(&first_server, link, &secret).unwrap();
    assert_eq!(first.players_port, relay.players_address().port());
    assert_eq!(first.public.as_deref(), Some("play.example.com:46060"));
    let deadline = Instant::now() + WITHIN;
    assert_eq!(
        relay.wait_linked(deadline),
        Some(first_server.local_addr().unwrap())
    );
    let second_server = game_server(2);
    let _second = dial(&second_server, link, &secret).unwrap();
    // The first link is closed by the relay as replaced.
    let reason = first.connection.wait_closed(Some(deadline));
    assert!(
        matches!(reason, Some(romevi_quic::Reason::Closed { code, .. }) if code == u64::from(close::REPLACED)),
        "{reason:?}"
    );
    assert_eq!(relay.links(), 2);
    assert_eq!(relay.server(), Some(second_server.local_addr().unwrap()));
}

#[test]
fn a_wrong_secret_installs_nothing() {
    let relay = Relay::start(&settings(&Secret::generate())).unwrap();
    let server = game_server(3);
    let error = dial(&server, relay.link_address().unwrap(), &Secret::generate())
        .err()
        .unwrap();
    assert!(matches!(error, link::DialError::Identity), "{error:?}");
    assert_eq!(relay.links(), 0);
    assert_eq!(relay.server(), None);
}

#[test]
fn a_stopped_relay_tells_its_server() {
    let secret = Secret::generate();
    let mut relay = Relay::start(&settings(&secret)).unwrap();
    let server = game_server(4);
    let dialled = dial(&server, relay.link_address().unwrap(), &secret).unwrap();
    relay.wait_linked(Instant::now() + WITHIN).unwrap();
    relay.stop();
    let reason = dialled
        .connection
        .wait_closed(Some(Instant::now() + WITHIN));
    assert!(
        matches!(reason, Some(romevi_quic::Reason::Closed { code, .. }) if code == u64::from(close::STOPPING)),
        "{reason:?}"
    );
}
