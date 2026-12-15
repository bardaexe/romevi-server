// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sign-in for the launcher: the one-shot `AUTH` request on the game port.
//!
//! Players sign in with their ROME VI portal account. The launcher, signed in to the portal
//! through its OAuth 2.0 server, asks the portal for a join ticket for this server ([`portal`]:
//! signed by the portal, naming this server's sign-in key, good for a minute and once). It sends
//! the ticket encrypted to this server's own key and gets a ticket of this server back
//! ([`crate::ticket`]) that the game later uses to join. No TLS or domain name is needed: the
//! launcher reads this server's public key from `PUBLIC 1` (or `romevi-server auth-key`), and a
//! ticket for any other key is refused, so a server in the middle gains nothing.
//!
//! Request:  `AUTH 1 <launcher key> <nonce> <sealed join ticket>`
//! Answer:   `TICKET <nonce> <sealed "ticket\tname\t-">` or `ERROR <why>` (the `-` is
//!           kept for released launchers)
//!
//! Keys and nonces are hex. The launcher makes a new X25519 key for each
//! request; both sides take X25519(its key, the other's key) through
//! HKDF-SHA256 (salt: launcher key then server key, info `romevi-auth-1`)
//! to one ChaCha20-Poly1305 key. The answer is sealed with that key under a
//! fresh nonce. The server checks the join ticket, then signs the player in
//! ([`accounts`](crate::accounts)).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::accounts::Store;
pub mod portal;
pub use portal::PortalKeys;

const INFO: &[u8] = b"romevi-auth-1";
/// How long a ticket holds.
pub const TICKET_LIFE: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Auth {
    store: Store,
    secret: StaticSecret,
    portal: PortalKeys,
    /// The server's key (64 hex): a join ticket the portal made for another is refused.
    server_key: std::sync::OnceLock<String>,
}

impl Auth {
    /// Sign-in for `store`'s profiles, with tickets checked against `portal`'s keys.
    pub fn new(store: Store, portal: PortalKeys) -> anyhow::Result<Self> {
        let secret = StaticSecret::from(store.auth_secret()?);
        Ok(Self {
            store,
            secret,
            portal,
            server_key: std::sync::OnceLock::new(),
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

    /// This server's public key, for the launcher's settings.
    pub fn public_key(&self) -> String {
        hex(PublicKey::from(&self.secret).as_bytes())
    }
    pub(crate) fn launcher_cipher(
        &self,
        theirs: [u8; 32],
    ) -> Result<ChaCha20Poly1305, romevi_session::Error> {
        let theirs = PublicKey::from(theirs);
        let shared = self.secret.diffie_hellman(&theirs);
        let mut salt = Vec::with_capacity(64);
        salt.extend_from_slice(theirs.as_bytes());
        salt.extend_from_slice(PublicKey::from(&self.secret).as_bytes());
        let mut key = [0; 32];
        Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes())
            .expand(b"romevi-launcher-presence-1", &mut key)
            .map_err(|_| romevi_session::Error::Launcher)?;
        Ok(ChaCha20Poly1305::new(&key.into()))
    }

    /// The answer to one `AUTH` frame.
    pub fn answer(&self, frame: &str) -> String {
        match self.answer_inner(frame) {
            Ok(answer) => answer,
            Err(Refused(why)) => format!("ERROR {why}"),
        }
    }

    fn answer_inner(&self, frame: &str) -> Result<String, Refused> {
        let mut fields = frame.split_whitespace();
        let (Some("AUTH"), Some(version), Some(theirs), Some(nonce), Some(sealed), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return Err(Refused("frame"));
        };
        if version != "1" {
            return Err(Refused("version"));
        }
        let theirs: [u8; 32] = unhex(theirs)
            .and_then(|b| b.try_into().ok())
            .ok_or(Refused("frame"))?;
        let nonce: [u8; 12] = unhex(nonce)
            .and_then(|b| b.try_into().ok())
            .ok_or(Refused("frame"))?;
        let sealed = unhex(sealed).ok_or(Refused("frame"))?;
        let cipher = cipher(&self.secret, &PublicKey::from(theirs));
        let token = cipher
            .decrypt(Nonce::from_slice(&nonce), sealed.as_slice())
            .map_err(|_| Refused("sealed"))?;
        let ticket = String::from_utf8(token).map_err(|_| Refused("sealed"))?;
        let account = self
            .portal
            .verify(
                &ticket,
                &self.public_key(),
                self.server_key.get().map(String::as_str),
                now(),
            )
            .map_err(|why| {
                info!("player", "a sign-in was refused: {why}");
                Refused(why)
            })?;
        let now = now();
        let profile = self
            .store
            .sign_in(&account.id, &account.name, now)
            .map_err(|error| {
                error!("player", "could not keep a profile: {error:#}");
                Refused("server")
            })?;
        if self
            .store
            .is_banned(profile.id)
            .map_err(|_| Refused("server"))?
        {
            return Err(Refused("banned"));
        }
        let key = self.store.ticket_key().map_err(|_| Refused("server"))?;
        let ticket = key.issue(profile.id, now + TICKET_LIFE.as_secs());
        // The third field (a Story character on older servers) stays for released launchers.
        let reply = format!("{ticket}\t{}\t-", profile.name);
        let mut nonce = [0; 12];
        getrandom::fill(&mut nonce).map_err(|_| Refused("server"))?;
        let sealed = cipher
            .encrypt(Nonce::from_slice(&nonce), reply.as_bytes())
            .map_err(|_| Refused("server"))?;
        Ok(format!("TICKET {} {}", hex(&nonce), hex(&sealed)))
    }
}

struct Refused(&'static str);

fn cipher(secret: &StaticSecret, theirs: &PublicKey) -> ChaCha20Poly1305 {
    let shared = secret.diffie_hellman(theirs);
    let mut salt = Vec::with_capacity(64);
    salt.extend_from_slice(theirs.as_bytes());
    salt.extend_from_slice(PublicKey::from(secret).as_bytes());
    let mut key = [0; 32];
    Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes())
        .expand(INFO, &mut key)
        .expect("32 bytes is a valid HKDF length");
    ChaCha20Poly1305::new(&key.into())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || text.len() > 2 * 8192 {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::portal::testing;
    use super::*;

    fn auth() -> Auth {
        Auth::new(Store::in_memory(), testing::keys()).unwrap()
    }

    /// The launcher's side.
    fn request(server: &str, ticket: &str) -> (String, ChaCha20Poly1305) {
        let server = PublicKey::from(<[u8; 32]>::try_from(unhex(server).unwrap()).unwrap());
        let mine = StaticSecret::from([9; 32]);
        let mut salt = PublicKey::from(&mine).as_bytes().to_vec();
        salt.extend_from_slice(server.as_bytes());
        let mut key = [0; 32];
        Hkdf::<Sha256>::new(Some(&salt), mine.diffie_hellman(&server).as_bytes())
            .expand(INFO, &mut key)
            .unwrap();
        let cipher = ChaCha20Poly1305::new(&key.into());
        let nonce = [1; 12];
        let sealed = cipher
            .encrypt(Nonce::from_slice(&nonce), ticket.as_bytes())
            .unwrap();
        (
            format!(
                "AUTH 1 {} {} {}",
                hex(PublicKey::from(&mine).as_bytes()),
                hex(&nonce),
                hex(&sealed)
            ),
            cipher,
        )
    }

    #[test]
    fn both_sides_derive_the_same_key() {
        let a = StaticSecret::from([1; 32]);
        let b = StaticSecret::from([2; 32]);
        // The server salts with (launcher, server); so does the launcher.
        let server_side = cipher(&a, &PublicKey::from(&b));
        let nonce = Nonce::from_slice(&[0; 12]);
        let sealed = server_side.encrypt(nonce, b"x".as_slice()).unwrap();
        let mut salt = PublicKey::from(&b).as_bytes().to_vec();
        salt.extend_from_slice(PublicKey::from(&a).as_bytes());
        let shared = b.diffie_hellman(&PublicKey::from(&a));
        let mut key = [0; 32];
        Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes())
            .expand(INFO, &mut key)
            .unwrap();
        assert_eq!(
            ChaCha20Poly1305::new(&key.into())
                .decrypt(nonce, sealed.as_slice())
                .unwrap(),
            b"x"
        );
    }

    #[test]
    fn a_portal_ticket_gets_a_sealed_server_ticket() {
        let auth = auth();
        let join = testing::ticket(&testing::claims(&auth.public_key(), now(), "j1"));
        let (frame, cipher) = request(&auth.public_key(), &join);
        let answer = auth.answer(&frame);
        let mut fields = answer.split(' ');
        assert_eq!(fields.next(), Some("TICKET"), "{answer}");
        let nonce = unhex(fields.next().unwrap()).unwrap();
        let sealed = unhex(fields.next().unwrap()).unwrap();
        let reply = String::from_utf8(
            cipher
                .decrypt(Nonce::from_slice(&nonce), sealed.as_slice())
                .unwrap(),
        )
        .unwrap();
        let mut parts = reply.split('\t');
        let ticket = parts.next().unwrap();
        assert_eq!(
            (parts.next(), parts.next()),
            (Some("Autumn_Leaf"), Some("-"))
        );
        let id = auth
            .store()
            .ticket_key()
            .unwrap()
            .check(ticket, now())
            .unwrap();
        assert_eq!(
            auth.store().profile(id).unwrap().unwrap().account,
            testing::ACCOUNT
        );
        // The same join ticket again: refused.
        assert_eq!(auth.answer(&frame), "ERROR replayed");
    }

    #[test]
    fn refusals_say_why() {
        let auth = auth();
        let other = auth_other();
        let elsewhere = testing::ticket(&testing::claims(&other.public_key(), now(), "j2"));
        let (frame, _) = request(&auth.public_key(), &elsewhere);
        assert_eq!(
            auth.answer(&frame),
            "ERROR audience",
            "a ticket for another server"
        );
        let (frame, _) = request(
            &other.public_key(),
            &testing::ticket(&testing::claims(&other.public_key(), now(), "j3")),
        );
        assert_eq!(
            auth.answer(&frame),
            "ERROR sealed",
            "sealed for another server"
        );
        let (frame, _) = request(&auth.public_key(), "not-a-ticket");
        assert_eq!(auth.answer(&frame), "ERROR ticket");
        assert_eq!(auth.answer("AUTH 2 aa bb cc"), "ERROR version");
        assert_eq!(auth.answer("AUTH 1 zz"), "ERROR frame");
    }

    fn auth_other() -> Auth {
        let store = Store::in_memory();
        let auth = Auth::new(store, testing::keys()).unwrap();
        assert_ne!(auth.public_key(), self::auth().public_key());
        auth
    }
}
