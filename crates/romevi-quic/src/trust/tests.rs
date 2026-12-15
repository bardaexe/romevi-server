// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::sync::{Arc, Mutex};

use rustls::{
    ClientConnection, ServerConnection,
    pki_types::{PrivateKeyDer, ServerName},
    server::{ClientHello, ResolvesServerCert},
    sign::CertifiedKey,
};

use super::*;
use crate::{config::ALPN, identity::Identity};

/// RFC 8032, test 1.
const SEED: [u8; 32] = [
    0x9d, 0x61, 0xb1, 0x9d, 0xef, 0xfd, 0x5a, 0x60, 0xba, 0x84, 0x4a, 0xf4, 0x92, 0xec, 0x2c, 0xc4,
    0x44, 0x49, 0xc5, 0x69, 0x7b, 0x32, 0x69, 0x19, 0x70, 0x3b, 0xac, 0x03, 0x1c, 0xae, 0x7f, 0x60,
];

/// SHA-256 of `302a300506032b6570032100 || d75a9801...07511a` (the SPKI of RFC 8032's key 1).
const SEED_FINGERPRINT: &str = "06e3fd8fda29bb60ab59557de61edb0aecdb231134be30e75b455f8e1b792fa9";

fn identity(seed: u8) -> Identity {
    Identity::from_seed(&[seed; 32]).expect("identity")
}

#[test]
fn fingerprint_of_a_known_key() {
    let identity = Identity::from_seed(&SEED).expect("identity");
    assert_eq!(identity.fingerprint().to_string(), SEED_FINGERPRINT);
    assert_eq!(
        Fingerprint::of_certificate(identity.certificate()),
        Some(identity.fingerprint())
    );
}

#[test]
fn identity_is_stable_across_restarts() {
    let first = Identity::from_seed(&SEED).expect("identity");
    let again = Identity::from_seed(&SEED).expect("identity");
    assert_eq!(first.fingerprint(), again.fingerprint());
    assert_ne!(first.fingerprint(), identity(7).fingerprint());
}

#[test]
fn fingerprint_text_round_trips() {
    let key: Fingerprint = SEED_FINGERPRINT.parse().expect("hex");
    assert_eq!(key.to_string(), SEED_FINGERPRINT);
    assert_eq!(
        SEED_FINGERPRINT.to_uppercase().parse::<Fingerprint>(),
        Ok(key)
    );
    assert_eq!("06e3".parse::<Fingerprint>(), Err(BadFingerprint));
    assert_eq!(
        SEED_FINGERPRINT.replace('0', "g").parse::<Fingerprint>(),
        Err(BadFingerprint)
    );
    assert!(key.matches(&key));
    assert!(!key.matches(&Fingerprint::from_bytes([0; 32])));
}

#[test]
fn garbage_is_not_a_certificate() {
    assert_eq!(Fingerprint::of_certificate(b"not a certificate"), None);
}

/// Runs a TLS 1.3 handshake in memory; the client's verifier decides.
fn handshake(trust: Trust, server: rustls::ServerConfig) -> (Result<(), rustls::Error>, Seen) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let client_config = client_tls(trust, ALPN, None, seen.clone()).expect("client config");
    let mut client = ClientConnection::new(
        Arc::new(client_config),
        ServerName::try_from(crate::config::SERVER_NAME).expect("name"),
    )
    .expect("client");
    let mut server = ServerConnection::new(Arc::new(server)).expect("server");
    let result = (|| {
        for _ in 0..16 {
            let mut bytes = Vec::new();
            while client.wants_write() {
                client.write_tls(&mut bytes).expect("write");
            }
            let mut slice = &bytes[..];
            while !slice.is_empty() {
                server.read_tls(&mut slice).expect("read");
            }
            server.process_new_packets()?;
            let mut bytes = Vec::new();
            while server.wants_write() {
                server.write_tls(&mut bytes).expect("write");
            }
            let mut slice = &bytes[..];
            while !slice.is_empty() {
                client.read_tls(&mut slice).expect("read");
            }
            client.process_new_packets()?;
            if !client.is_handshaking() && !server.is_handshaking() {
                return Ok(());
            }
        }
        Err(rustls::Error::General("handshake did not finish".into()))
    })();
    let seen = std::mem::take(&mut *seen.lock().unwrap());
    (result, seen)
}

fn server_tls(identity: &Identity) -> rustls::ServerConfig {
    identity.server_tls(ALPN, None).expect("server config")
}

#[test]
fn verifier_accepts_the_pinned_key() {
    let server = identity(1);
    let (result, seen) = handshake(Trust::Key(server.fingerprint()), server_tls(&server));
    result.expect("handshake");
    assert_eq!(seen.key, Some(server.fingerprint()));
    assert!(!seen.refused);
}

#[test]
fn verifier_refuses_another_key() {
    let server = identity(1);
    let other = identity(2);
    let (result, seen) = handshake(Trust::Key(other.fingerprint()), server_tls(&server));
    assert!(result.is_err());
    assert!(seen.refused);
    assert_eq!(seen.key, None);
}

#[test]
fn loopback_trust_accepts_any_key_and_reports_it() {
    let server = identity(3);
    let (result, seen) = handshake(Trust::Loopback, server_tls(&server));
    result.expect("handshake");
    assert_eq!(seen.key, Some(server.fingerprint()));
}

/// Presents one identity's certificate but signs with another key.
#[derive(Debug)]
struct Impostor(Arc<CertifiedKey>);

impl ResolvesServerCert for Impostor {
    fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(self.0.clone())
    }
}

#[test]
fn verifier_refuses_the_right_key_with_a_bad_signature() {
    let genuine = identity(4);
    let thief = identity(5);
    let signer = provider()
        .key_provider
        .load_private_key(PrivateKeyDer::Pkcs8(thief.key.clone_key()))
        .expect("key");
    let certified = CertifiedKey::new(vec![genuine.certificate.clone()], signer);
    let mut server = rustls::ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("tls 1.3")
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(Impostor(Arc::new(certified))));
    server.alpn_protocols = vec![ALPN.to_vec()];
    for trust in [Trust::Key(genuine.fingerprint()), Trust::Loopback] {
        let (result, seen) = handshake(trust, server.clone());
        assert!(result.is_err(), "{trust:?}: a forged signature must fail");
        assert!(seen.refused, "{trust:?}");
    }
}
