// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Signing in through the launcher (`AUTH`).
//!
//! The launcher, signed in to the portal, gets a one-minute join ticket for this server and
//! sends it sealed to the server's sign-in key (an X25519 key; `PUBLIC 1` and
//! `romevi-server auth-key` give it) on a one-shot stream:
//!
//! ```text
//! AUTH 1 <launcher key> <nonce> <sealed join ticket>
//! TICKET <nonce> <sealed reply>        or        ERROR <word>
//! ```
//!
//! Both ways use one ChaCha20-Poly1305 key: HKDF-SHA256 over the X25519 shared secret, salted
//! with the launcher's public key then the server's, info `romevi-auth-1`. The reply is
//! `<server ticket>\t<profile name>\t-`.

use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::identity::ticket::Key;
use crate::store::accounts::Store;

pub(crate) mod door;
pub mod names;
pub mod portal;
pub(crate) mod tests_here;
pub use names::Names;
pub use portal::PortalKeys;
use portal::hex;

/// What the sign-in key is derived for.
const INFO: &[u8] = b"romevi-auth-1";
/// What a launcher's lease stream key is derived for.
const LEASE_INFO: &[u8] = b"romevi-launcher-presence-1";
/// How long a server ticket holds.
pub const TICKET_LIFE: Duration = Duration::from_secs(24 * 60 * 60);
/// The longest sealed join ticket taken, in hex digits.
const MAX_SEALED_HEX: usize = 16 * 1024;
/// An X25519 public key, and the ChaCha20-Poly1305 key made from two of them, in bytes.
pub(crate) const KEY_LEN: usize = 32;
/// A ChaCha20-Poly1305 nonce, in bytes.
pub(crate) const NONCE_LEN: usize = 12;
/// Hex digits per byte.
const HEX_PER_BYTE: usize = 2;

/// The sign-in service: the profile store, the server's sign-in key and the portal's keys.
pub struct Auth {
    store: Store,
    secret: StaticSecret,
    public: [u8; KEY_LEN],
    portal: PortalKeys,
    server_key: OnceLock<String>,
    /// The names the accounts that signed in proved.
    pub(crate) names: Names,
    /// What this server asks of their PCs.
    pub(crate) door: door::Door,
}

/// Why a sign-in was refused: the word after `ERROR`.
type Refused = &'static str;

impl Auth {
    pub fn new(store: Store, portal: PortalKeys) -> anyhow::Result<Self> {
        let secret = StaticSecret::from(store.auth_secret()?);
        let public = PublicKey::from(&secret).to_bytes();
        Ok(Self {
            store,
            secret,
            public,
            portal,
            server_key: OnceLock::new(),
            names: Names::default(),
            door: Default::default(),
        })
    }

    /// The server's key (its fingerprint, 64 hex): a join ticket whose `key` claim names
    /// another is refused (`ERROR audience`). Set once, by the server it signs players in to.
    pub fn set_server_key(&self, key: &str) {
        let _ = self.server_key.set(key.to_ascii_lowercase());
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The portal players sign in with.
    pub fn portal(&self) -> &str {
        self.portal.issuer()
    }

    /// The sign-in key: the X25519 public key, 64 lowercase hex digits.
    pub fn public_key(&self) -> String {
        hex(&self.public)
    }

    /// The key of a launcher's lease stream, for the launcher whose public key is `theirs`.
    pub(crate) fn launcher_cipher(
        &self,
        theirs: [u8; KEY_LEN],
    ) -> Result<ChaCha20Poly1305, romevi_session::Error> {
        self.cipher(theirs, LEASE_INFO)
            .ok_or(romevi_session::Error::Launcher)
    }

    /// One ChaCha20-Poly1305 key shared with the launcher whose public key is `theirs`.
    fn cipher(&self, theirs: [u8; KEY_LEN], info: &[u8]) -> Option<ChaCha20Poly1305> {
        let shared = self.secret.diffie_hellman(&PublicKey::from(theirs));
        // The salt is both public keys, theirs first.
        let mut salt = [0u8; 2 * KEY_LEN];
        salt[..KEY_LEN].copy_from_slice(&theirs);
        salt[KEY_LEN..].copy_from_slice(&self.public);
        let mut key = [0u8; KEY_LEN];
        Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes())
            .expand(info, &mut key)
            .ok()?;
        Some(ChaCha20Poly1305::new(&key.into()))
    }

    /// The answer line to one `AUTH` line.
    pub fn answer(&self, frame: &str) -> String {
        self.sign_in(frame)
            .unwrap_or_else(|word| format!("ERROR {word}"))
    }

    fn sign_in(&self, frame: &str) -> Result<String, Refused> {
        let fields: Vec<&str> = frame.split_whitespace().collect();
        let [command, version, theirs, nonce, sealed] = fields[..] else {
            return Err("frame");
        };
        if command != "AUTH" {
            return Err("frame");
        }
        if version != "1" {
            return Err("version");
        }
        let theirs: [u8; KEY_LEN] = unhex(theirs, KEY_LEN * HEX_PER_BYTE)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or("frame")?;
        let nonce: [u8; NONCE_LEN] = unhex(nonce, NONCE_LEN * HEX_PER_BYTE)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or("frame")?;
        let sealed = unhex(sealed, MAX_SEALED_HEX).ok_or("frame")?;

        let cipher = self.cipher(theirs, INFO).ok_or("server")?;
        let opened = cipher
            .decrypt(Nonce::from_slice(&nonce), sealed.as_slice())
            .map_err(|_| "sealed")?;
        let join_ticket = std::str::from_utf8(&opened).map_err(|_| "sealed")?;

        let now = now();
        let server_key = self.server_key.get().map(String::as_str);
        let account = self
            .portal
            .verify(join_ticket, &self.public_key(), server_key, now)
            .inspect_err(|word| info!("player", "a sign-in was refused: {word}"))?;
        let kept = self.store.sign_in(&account.id, &account.name, now);
        let profile = kept.map_err(|error| {
            error!("player", "could not keep a profile: {error:#}");
            "server"
        })?;
        let banned = self.store.is_banned(profile.id, now);
        if banned.map_err(|_| "server")? {
            return Err("banned");
        }
        let ends = self.door.admit(&account, now, TICKET_LIFE)?;
        self.names.signed_in(&account);
        let key = Key::stored_in(&self.store).map_err(|_| "server")?;
        let ticket = key.issue(profile.id, ends);
        let reply = format!("{ticket}\t{}\t-", profile.name);

        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| "server")?;
        let sealed = cipher
            .encrypt(Nonce::from_slice(&nonce), reply.as_bytes())
            .map_err(|_| "server")?;
        Ok(format!("TICKET {} {}", hex(&nonce), hex(&sealed)))
    }
}

/// Unix seconds now (0 before 1970).
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Hex of at most `max` digits (either case) to bytes.
fn unhex(text: &str, max: usize) -> Option<Vec<u8>> {
    if text.len() > max || !text.len().is_multiple_of(2) {
        return None;
    }
    let (pairs, _) = text.as_bytes().as_chunks::<2>();
    pairs
        .iter()
        .map(|&[high, low]| Some((digit(high)? << 4) | digit(low)?))
        .collect()
}

fn digit(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).map(|value| value as u8)
}

#[cfg(test)]
mod tests {
    use super::portal::testing;
    use super::*;
    use crate::store::bans::Reason;

    const LAUNCHER_SECRET: [u8; KEY_LEN] = [11; 32];
    const NONCE: [u8; NONCE_LEN] = [4; 12];

    fn auth() -> Auth {
        Auth::new(Store::in_memory(), testing::keys()).unwrap()
    }

    /// The key a launcher derives on its own, for a server whose sign-in key is `server`.
    fn launcher_cipher(launcher: [u8; KEY_LEN], server: [u8; KEY_LEN]) -> ChaCha20Poly1305 {
        let secret = StaticSecret::from(launcher);
        let ours = PublicKey::from(&secret).to_bytes();
        let shared = secret.diffie_hellman(&PublicKey::from(server));
        let mut salt = ours.to_vec();
        salt.extend_from_slice(&server);
        let mut key = [0; 32];
        Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes())
            .expand(b"romevi-auth-1", &mut key)
            .unwrap();
        ChaCha20Poly1305::new(&key.into())
    }

    fn server_public(auth: &Auth) -> [u8; KEY_LEN] {
        unhex(&auth.public_key(), 64).unwrap().try_into().unwrap()
    }

    /// A launcher's `AUTH` line carrying `join_ticket`, sealed to the sign-in key `server`.
    fn request(server: [u8; KEY_LEN], join_ticket: &str) -> String {
        let ours = PublicKey::from(&StaticSecret::from(LAUNCHER_SECRET)).to_bytes();
        let sealed = launcher_cipher(LAUNCHER_SECRET, server)
            .encrypt(Nonce::from_slice(&NONCE), join_ticket.as_bytes())
            .unwrap();
        format!("AUTH 1 {} {} {}", hex(&ours), hex(&NONCE), hex(&sealed))
    }

    /// The reply's fields, opened as the launcher does.
    fn reply(server: [u8; KEY_LEN], answer: &str) -> Vec<String> {
        let fields: Vec<&str> = answer.split(' ').collect();
        assert_eq!(fields[0], "TICKET", "{answer}");
        let nonce = unhex(fields[1], 24).unwrap();
        let clear = launcher_cipher(LAUNCHER_SECRET, server)
            .decrypt(
                Nonce::from_slice(&nonce),
                unhex(fields[2], usize::MAX).unwrap().as_slice(),
            )
            .unwrap();
        String::from_utf8(clear)
            .unwrap()
            .split('\t')
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn both_sides_derive_the_same_key() {
        let server_secret = [21u8; 32];
        let server = PublicKey::from(&StaticSecret::from(server_secret)).to_bytes();
        let theirs = PublicKey::from(&StaticSecret::from(LAUNCHER_SECRET)).to_bytes();
        let auth = Auth {
            store: Store::in_memory(),
            secret: StaticSecret::from(server_secret),
            public: server,
            portal: testing::keys(),
            server_key: OnceLock::new(),
            names: Names::default(),
            door: Default::default(),
        };
        let sealed = auth
            .cipher(theirs, INFO)
            .unwrap()
            .encrypt(Nonce::from_slice(&NONCE), b"x".as_slice())
            .unwrap();
        let opened = launcher_cipher(LAUNCHER_SECRET, server)
            .decrypt(Nonce::from_slice(&NONCE), sealed.as_slice())
            .unwrap();
        assert_eq!(opened, b"x");
    }

    #[test]
    fn a_portal_ticket_gets_a_sealed_server_ticket() {
        let auth = auth();
        let server = server_public(&auth);
        let join_ticket = testing::ticket(&testing::claims(&auth.public_key(), now(), "one"));
        let frame = request(server, &join_ticket);
        let answer = auth.answer(&frame);
        assert!(answer.starts_with("TICKET "), "{answer}");
        let fields = reply(server, &answer);
        assert_eq!(fields[1..], ["Autumn_Leaf", "-"]);
        let profile = Key::stored_in(auth.store())
            .unwrap()
            .check(&fields[0], now())
            .unwrap();
        let profile = auth.store().profile(profile).unwrap().unwrap();
        assert_eq!(profile.account, testing::ACCOUNT);
        assert_eq!(auth.answer(&frame), "ERROR replayed");
    }

    #[test]
    fn refusals_say_why() {
        let auth = auth();
        let server = server_public(&auth);
        let elsewhere = testing::ticket(&testing::claims(&"bb".repeat(32), now(), "a"));
        assert_eq!(auth.answer(&request(server, &elsewhere)), "ERROR audience");
        let other = server_public(&self::auth());
        let ours = testing::ticket(&testing::claims(&auth.public_key(), now(), "b"));
        assert_eq!(auth.answer(&request(other, &ours)), "ERROR sealed");
        assert_eq!(
            auth.answer(&request(server, "not-a-ticket")),
            "ERROR ticket"
        );
        assert_eq!(auth.answer("AUTH 2 aa bb cc"), "ERROR version");
        assert_eq!(auth.answer("AUTH 1 zz"), "ERROR frame");
        assert_eq!(auth.answer("LOGIN 1 aa bb cc"), "ERROR frame");
        // A key of the wrong length, and hex that is not hex.
        let frame = request(server, &ours);
        let short = frame.replacen("AUTH 1 ", "AUTH 1 00", 1);
        assert_eq!(auth.answer(&short), "ERROR frame");
        let odd = format!("{frame}0");
        assert_eq!(auth.answer(&odd), "ERROR frame");
        // Upper-case hex is read too; the join ticket refused as sealed wrongly was not spent.
        assert!(auth.answer(&frame.to_uppercase()).starts_with("TICKET "));
        assert_eq!(auth.answer(&frame), "ERROR replayed");
    }

    #[test]
    fn a_banned_account_is_told_so() {
        let auth = auth();
        let server = server_public(&auth);
        let first = testing::ticket(&testing::claims(&auth.public_key(), now(), "first"));
        assert!(auth.answer(&request(server, &first)).starts_with("TICKET "));
        let profile = crate::store::accounts::profile_id(testing::ACCOUNT);
        auth.store()
            .ban_account(profile, 0, &Reason::parse("cheating").unwrap(), now(), None)
            .unwrap();
        let again = testing::ticket(&testing::claims(&auth.public_key(), now(), "again"));
        assert_eq!(auth.answer(&request(server, &again)), "ERROR banned");
    }

    #[test]
    fn every_store_has_its_own_sign_in_key() {
        let (one, two) = (auth().public_key(), auth().public_key());
        assert_ne!(one, two);
        for key in [one, two] {
            assert_eq!(key.len(), 64);
            assert!(key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        }
    }
}
