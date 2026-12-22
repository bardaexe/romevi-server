// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The secret a relay and its game server share (link version 1), and what is derived from it.
//!
//! Its text is `romevi_rs_` and 43 base64url characters: 32 random bytes. Only that form is
//! taken, so a weak hand-typed secret can never be set (the relay's certificate is derived from
//! it and is public, which would let a weak one be guessed offline). Everything else comes from
//! it with HKDF-SHA256: the relay's Ed25519 key, the key of the server's proof, and each link's
//! two tunnel keys (salted with both sides' nonces). The secret is never logged or sent, and its
//! bytes are cleared when it is dropped.

use std::fmt;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use romevi_quic::{
    Fingerprint, Identity,
    tunnel::{KEY_BYTES, Key, Keys},
};
use sha2::Sha256;
use zeroize::Zeroizing;

/// What every secret's text starts with.
pub const PREFIX: &str = "romevi_rs_";
/// The secret's random bytes.
pub const SECRET_BYTES: usize = 32;
/// The base64url characters of [`SECRET_BYTES`] bytes, without padding.
pub const SECRET_CHARACTERS: usize = 43;
/// The bytes of a link's nonce (each side makes one).
pub const NONCE_BYTES: usize = 32;

/// The HKDF labels (`info`) of link version 1.
const IDENTITY_INFO: &[u8] = b"romevi relay identity 1";
const PROOF_INFO: &[u8] = b"romevi relay proof 1";
const TO_SERVER_INFO: &[u8] = b"romevi relay tunnel 1 to server";
const TO_PLAYERS_INFO: &[u8] = b"romevi relay tunnel 1 to players";

/// The shared secret. Never printed by `Debug`.
#[derive(Clone)]
pub struct Secret(Zeroizing<[u8; SECRET_BYTES]>);

/// Why a text is not a secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotASecret;

impl fmt::Display for NotASecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "a relay secret is {PREFIX} and {SECRET_CHARACTERS} characters, as `romevi-relay init` or `romevi-relay secret` makes it"
        )
    }
}

impl std::error::Error for NotASecret {}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl Secret {
    /// A new random secret.
    pub fn generate() -> Self {
        let mut bytes = Zeroizing::new([0u8; SECRET_BYTES]);
        getrandom::fill(&mut bytes[..]).expect("the operating system's random source");
        Self(bytes)
    }

    /// The secret in its text form, exactly; anything else is refused.
    pub fn parse(text: &str) -> Result<Self, NotASecret> {
        let encoded = text.strip_prefix(PREFIX).ok_or(NotASecret)?;
        if encoded.len() != SECRET_CHARACTERS {
            return Err(NotASecret);
        }
        let decoded = Zeroizing::new(URL_SAFE_NO_PAD.decode(encoded).map_err(|_| NotASecret)?);
        let mut bytes = Zeroizing::new([0u8; SECRET_BYTES]);
        if decoded.len() != SECRET_BYTES {
            return Err(NotASecret);
        }
        bytes.copy_from_slice(&decoded);
        // Only the canonical text: the last character's unused bits must be clear.
        let canonical = Self(bytes);
        if *canonical.text() != text {
            return Err(NotASecret);
        }
        Ok(canonical)
    }

    /// The text form, for `init` and `secret` to print once.
    pub fn text(&self) -> Zeroizing<String> {
        Zeroizing::new(format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(&self.0[..])))
    }

    fn derive(&self, salt: Option<&[u8]>, info: &[u8]) -> Zeroizing<[u8; KEY_BYTES]> {
        let mut out = Zeroizing::new([0u8; KEY_BYTES]);
        Hkdf::<Sha256>::new(salt, &self.0[..])
            .expand(info, &mut out[..])
            .expect("32 bytes are within HKDF-SHA256's output");
        out
    }

    /// The relay's identity: its certificate's key, derived, so the server can pin it.
    pub fn identity(&self) -> Identity {
        Identity::from_seed(&self.derive(None, IDENTITY_INFO))
            .expect("an Ed25519 key from any 32-byte seed")
    }

    /// The relay identity's fingerprint: what the server pins when it dials.
    pub fn fingerprint(&self) -> Fingerprint {
        self.identity().fingerprint()
    }

    /// The key of the server's proof (`PROOF`).
    pub fn proof_key(&self) -> Zeroizing<[u8; KEY_BYTES]> {
        self.derive(None, PROOF_INFO)
    }

    /// The tunnel keys of one link, from both sides' nonces.
    pub fn tunnel_keys(&self, server_nonce: &[u8], relay_nonce: &[u8]) -> Keys {
        let salt = [server_nonce, relay_nonce].concat();
        Keys {
            to_server: Key::new(*self.derive(Some(&salt), TO_SERVER_INFO)),
            to_players: Key::new(*self.derive(Some(&salt), TO_PLAYERS_INFO)),
        }
    }
}

/// A fresh random nonce.
pub fn nonce() -> [u8; NONCE_BYTES] {
    let mut nonce = [0u8; NONCE_BYTES];
    getrandom::fill(&mut nonce).expect("the operating system's random source");
    nonce
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed secret for the vectors: 32 bytes 0, 1, 2, ...
    fn fixed() -> Secret {
        let mut bytes = Zeroizing::new([0u8; SECRET_BYTES]);
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = index as u8;
        }
        Secret(bytes)
    }

    #[test]
    fn only_the_generated_form_is_taken() {
        let secret = Secret::generate();
        let text = secret.text();
        assert!(text.starts_with(PREFIX));
        assert_eq!(text.len(), PREFIX.len() + SECRET_CHARACTERS);
        assert_eq!(*Secret::parse(&text).unwrap().text(), *text);
        let fixed = fixed().text();
        assert_eq!(
            fixed.as_str(),
            "romevi_rs_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"
        );
        for wrong in [
            "",
            "hunter2",
            "romevi_rs_",
            "romevi_rs_short",
            "romevi_sk_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
            "romevi_rs_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=",
            "romevi_rs_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh9",
            "romevi_rs_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh+",
            " romevi_rs_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
        ] {
            assert_eq!(Secret::parse(wrong).err(), Some(NotASecret), "{wrong}");
        }
        assert_eq!(format!("{secret:?}"), "Secret(..)");
    }

    /// Link version 1's derivations must never drift: these vectors were computed apart from
    /// this code (RFC 5869's HKDF-SHA256 over the fixed secret).
    #[test]
    fn derivations_are_stable() {
        let secret = fixed();
        assert_eq!(
            hex(&secret.derive(None, IDENTITY_INFO)[..]),
            "f91e4eb657a031a5a806c5b9c0fa4fe8e662888058ef42ceb738c4231d1b35ea"
        );
        assert_eq!(
            hex(&secret.proof_key()[..]),
            "eef05ef322a805785239cbb9d09454ac8113e5dabd1576ca4b8ba16b9b855fb5"
        );
        let salt = [[1u8; NONCE_BYTES], [2u8; NONCE_BYTES]].concat();
        assert_eq!(
            hex(&secret.derive(Some(&salt), TO_SERVER_INFO)[..]),
            "6143efed0a6e8aac1646e30ef862d39b81349eb22612fd8538604c947ff734b4"
        );
        assert_eq!(
            hex(&secret.derive(Some(&salt), TO_PLAYERS_INFO)[..]),
            "a202a97057abe20beac6e329dd1803a9965eb6dbefe22398020dfc8db29c7d68"
        );
        assert_eq!(secret.fingerprint(), fixed().fingerprint());
        let keys = secret.tunnel_keys(&[1; NONCE_BYTES], &[2; NONCE_BYTES]);
        let other_link = secret.tunnel_keys(&[1; NONCE_BYTES], &[3; NONCE_BYTES]);
        assert_ne!(seal_with(&keys.to_server), seal_with(&keys.to_players));
        assert_ne!(seal_with(&keys.to_server), seal_with(&other_link.to_server));
    }

    #[test]
    fn two_secrets_give_two_identities() {
        assert_ne!(
            Secret::generate().fingerprint(),
            Secret::generate().fingerprint()
        );
    }

    fn seal_with(key: &Key) -> Vec<u8> {
        let mut out = Vec::new();
        let frame = romevi_quic::tunnel::Frame {
            kind: romevi_quic::tunnel::Kind::Ping,
            verified: false,
            player: None,
            payload: &[7; 8],
        };
        romevi_quic::tunnel::seal(key, 1, &frame, &mut out);
        out
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}
