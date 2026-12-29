// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The RCON password: which ones are taken, how one typed in the game is compared, and how the two
//! sides of an RCON connection prove to each other that they know it without sending it.
//!
//! Nothing here keeps the password itself. What a player typed is compared as a keyed hash under a
//! key of this run; a connection's proofs are made with a key drawn from the password by
//! PBKDF2-HMAC-SHA256, each over both sides' nonces and the server's certificate, so a proof heard
//! once is worth nothing on another connection or to somebody in between.
use hmac::{Hmac, Mac};
use romevi_session::console::{MAX_PASSWORD, Typed};
use sha2::Sha256;
use std::sync::OnceLock;
use zeroize::Zeroizing;

/// The fewest characters of a password.
pub const MIN_CHARACTERS: usize = 12;
/// The fewest different characters in it.
const MIN_DIFFERENT: usize = 6;
/// The fewest characters it has besides the words everybody tries first.
const MIN_BESIDES_WORDS: usize = 8;
/// The words everybody tries first, in small letters.
const FIRST_TRIED: &[&str] = &[
    "password",
    "passwort",
    "passw0rd",
    "rcon",
    "romevi",
    "rome",
    "admin",
    "server",
    "secret",
    "letmein",
    "qwertyuiop",
    "qwerty",
    "asdfgh",
    "changeme",
    "1234567890",
    "123456",
    "1234",
];

/// How many rounds PBKDF2 makes: what each guess costs somebody who listened to a sign-in.
pub const ROUNDS: u32 = 600_000;
/// The length of a nonce, a salt, a key and a proof, in bytes.
pub const LENGTH: usize = 32;
/// What the client's proof begins with, and the server's: one is never the other.
const CLIENT_SAYS: &[u8] = b"romevi-rcon-1 client";
const SERVER_SAYS: &[u8] = b"romevi-rcon-1 server";

/// 32 bytes: a nonce, a salt, a proof or the hash of a certificate.
pub type Bytes = [u8; LENGTH];

/// Random bytes.
pub fn random() -> Bytes {
    let mut bytes = Bytes::default();
    getrandom::fill(&mut bytes).expect("the operating system's random source failed");
    bytes
}

/// The password the owner set, as the server keeps it.
pub struct RconPassword {
    /// A key of this run, for [`RconPassword::is`].
    run_key: Zeroizing<Bytes>,
    /// The password under `run_key`.
    hashed: Bytes,
    /// Drawn from the password (`drawn`), once it is there.
    key: OnceLock<Zeroizing<Bytes>>,
    /// The password, until the key is drawn.
    text: std::sync::Mutex<Option<Zeroizing<String>>>,
    pub salt: Bytes,
    pub rounds: u32,
}

impl std::fmt::Debug for RconPassword {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("RconPassword(..)")
    }
}

/// What both sides of a connection put under their proofs.
#[derive(Clone, Copy)]
pub struct Exchange<'a> {
    pub client_nonce: &'a Bytes,
    pub server_nonce: &'a Bytes,
    /// SHA-256 of the certificate the server showed (its DER form).
    pub certificate: &'a Bytes,
}

impl Exchange<'_> {
    fn proof(&self, key: &Bytes, says: &[u8]) -> Hmac<Sha256> {
        let mut proof = keyed(key);
        proof.update(says);
        proof.update(self.client_nonce);
        proof.update(self.server_nonce);
        proof.update(self.certificate);
        proof
    }

    /// The proof a client that knows `key` sends.
    pub fn of_client(&self, key: &Bytes) -> Bytes {
        self.proof(key, CLIENT_SAYS).finalize().into_bytes().into()
    }

    /// The proof a server that knows `key` sends.
    pub fn of_server(&self, key: &Bytes) -> Bytes {
        self.proof(key, SERVER_SAYS).finalize().into_bytes().into()
    }
}

fn keyed(key: &[u8]) -> Hmac<Sha256> {
    Hmac::<Sha256>::new_from_slice(key).expect("a key of any length")
}

/// The key drawn from `password`: PBKDF2-HMAC-SHA256, one block of it.
pub fn draw(password: &str, salt: &[u8], rounds: u32) -> Zeroizing<Bytes> {
    /// The number of the block, which PBKDF2 puts behind the salt.
    const FIRST_BLOCK: [u8; 4] = 1u32.to_be_bytes();
    let under = keyed(password.as_bytes());
    let mut first = under.clone();
    first.update(salt);
    first.update(&FIRST_BLOCK);
    let mut last: Bytes = first.finalize().into_bytes().into();
    let mut key = Zeroizing::new(last);
    for _ in 1..rounds {
        let mut next = under.clone();
        next.update(&last);
        last = next.finalize().into_bytes().into();
        for (byte, more) in key.iter_mut().zip(last) {
            *byte ^= more;
        }
    }
    key
}

impl RconPassword {
    /// The password `text`; why it is not taken otherwise (never with the text).
    pub fn new(text: &str, rounds: u32) -> Result<Self, String> {
        check(text)?;
        let run_key = Zeroizing::new(random());
        Ok(Self {
            hashed: under(&run_key, text).finalize().into_bytes().into(),
            run_key,
            key: OnceLock::new(),
            text: std::sync::Mutex::new(Some(Zeroizing::new(text.to_owned()))),
            salt: random(),
            rounds,
        })
    }

    /// Whether `typed` is the password, taking as long whichever it is.
    pub fn is(&self, typed: &Typed) -> bool {
        // An oversized one is not even hashed: how long the password is, is no secret worth more.
        typed.expose().len() <= MAX_PASSWORD
            && under(&self.run_key, typed.expose())
                .verify_slice(&self.hashed)
                .is_ok()
    }

    /// The key of the proofs. The first call draws it, which takes a moment.
    pub fn key(&self) -> &Bytes {
        self.key.get_or_init(|| {
            let text = self.text.lock().unwrap_or_else(|e| e.into_inner()).take();
            draw(
                text.as_deref().map_or("", String::as_str),
                &self.salt,
                self.rounds,
            )
        })
    }

    /// Whether `proof` is that of a client that knows the password, taking as long whichever it is.
    pub fn proves(&self, exchange: &Exchange<'_>, proof: &Bytes) -> bool {
        exchange
            .proof(self.key(), CLIENT_SAYS)
            .verify_slice(proof)
            .is_ok()
    }
}

fn under(key: &Bytes, text: &str) -> Hmac<Sha256> {
    let mut hashed = keyed(key);
    hashed.update(text.as_bytes());
    hashed
}

/// Whether `text` may be the password; the error says what one needs.
pub fn check(text: &str) -> Result<(), String> {
    let characters = text.chars().count();
    if characters < MIN_CHARACTERS || text.len() > MAX_PASSWORD {
        return Err(format!(
            "it needs {MIN_CHARACTERS} characters or more, and at most {MAX_PASSWORD} bytes"
        ));
    }
    if text.chars().any(char::is_control) || text.trim() != text {
        return Err("it has a white space at an end, or a character nobody can type".to_owned());
    }
    let mut different: Vec<char> = text.chars().collect();
    different.sort_unstable();
    different.dedup();
    if different.len() < MIN_DIFFERENT {
        return Err(format!(
            "it needs {MIN_DIFFERENT} different characters or more"
        ));
    }
    let mut besides = text.to_lowercase();
    for word in FIRST_TRIED {
        besides = besides.replace(word, "");
    }
    if besides.chars().count() < MIN_BESIDES_WORDS {
        return Err("it is one of those everybody tries first".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "seven lazy otters";

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn weak_passwords_are_refused_without_being_named() {
        for weak in [
            "",
            "short",
            "aaaaaaaaaaaaaaaa",
            "abababababababab",
            "password1234",
            "Admin1234567890",
            "romevi-server-1",
            " seven lazy otters",
            "seven lazy\totters",
        ] {
            let why = check(weak).unwrap_err();
            assert!(weak.is_empty() || !why.contains(weak), "{why}");
        }
        assert!(check(&"xy7!kd".repeat(MAX_PASSWORD)).is_err());
        assert_eq!(check(GOOD), Ok(()));
        assert_eq!(check("Vb8#kq02LmZt"), Ok(()));
    }

    /// The same numbers as the editor's extension holds its own proofs against
    /// (`tools/vscode/test/unit/rcon.test.ts`).
    #[test]
    fn both_sides_draw_the_same_proofs() {
        let exchange = Exchange {
            client_nonce: &[1; 32],
            server_nonce: &[2; 32],
            certificate: &[3; 32],
        };
        assert_eq!(
            hex(&exchange.of_client(&[7; 32])),
            "65e441a5f750753890849ed95675321103f01a23a7fbb72e0a34d9f39a8d3b8a"
        );
        assert_eq!(
            hex(&exchange.of_server(&[7; 32])),
            "de603111450eee9b8fd7cf5ce55c22b9573bd40c8748aef766d720d73dbae7bc"
        );
    }

    /// The well-known vectors of PBKDF2-HMAC-SHA256.
    #[test]
    fn the_key_is_pbkdf2_s() {
        for (rounds, key) in [
            (
                1,
                "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b",
            ),
            (
                2,
                "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43",
            ),
            (
                4096,
                "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a",
            ),
        ] {
            assert_eq!(hex(&*draw("password", b"salt", rounds)), key, "{rounds}");
        }
    }

    #[test]
    fn what_a_player_types_is_the_password_or_not() {
        let password = RconPassword::new(GOOD, 1).unwrap();
        assert!(password.is(&Typed::new(GOOD.to_owned())));
        for wrong in [
            "",
            "seven lazy otter",
            "Seven lazy otters",
            &"x".repeat(1 << 16),
        ] {
            assert!(!password.is(&Typed::new(wrong.to_owned())));
        }
        assert_eq!(format!("{password:?}"), "RconPassword(..)");
    }

    #[test]
    fn a_proof_holds_for_its_own_connection_only() {
        let password = RconPassword::new(GOOD, 2).unwrap();
        let key = draw(GOOD, &password.salt, 2);
        let (client, server, certificate) = (random(), random(), random());
        let exchange = Exchange {
            client_nonce: &client,
            server_nonce: &server,
            certificate: &certificate,
        };
        let proof = exchange.of_client(&key);
        assert!(password.proves(&exchange, &proof));
        assert!(!password.proves(&exchange, &exchange.of_server(&key)));
        // Heard once and said again: the server's nonce is another. Passed on by somebody in
        // between: the certificate is another.
        let other = random();
        for elsewhere in [
            Exchange {
                server_nonce: &other,
                ..exchange
            },
            Exchange {
                certificate: &other,
                ..exchange
            },
            Exchange {
                client_nonce: &other,
                ..exchange
            },
        ] {
            assert!(!password.proves(&elsewhere, &proof));
        }
        let wrong = draw("seven lazy otter", &password.salt, 2);
        assert!(!password.proves(&exchange, &exchange.of_client(&wrong)));
    }
}
