//! Sign-in for the launcher: the one-shot `AUTH` request on the game port.
//!
//! The launcher has the player's Discord login. It sends the Discord access
//! token, encrypted to this server's own key, and gets a ticket back
//! ([`ticket`]) that the game later uses to join. No TLS or domain name is
//! needed: the launcher knows this server's public key in advance (printed
//! by `darner-server auth-key`), so nobody between can read or answer for it.
//!
//! Request:  `AUTH 1 <launcher key> <nonce> <sealed token>`
//! Answer:   `TICKET <nonce> <sealed "ticket\tname\tcharacter">` or `ERROR <why>`
//!
//! Keys and nonces are hex. The launcher makes a new X25519 key for each
//! request; both sides take X25519(its key, the other's key) through
//! HKDF-SHA256 (salt: launcher key then server key, info `darner-auth-1`)
//! to one ChaCha20-Poly1305 key. The answer is sealed with that key under a
//! fresh nonce. The server asks Discord who the token belongs to (curl, so
//! the server carries no TLS code), then signs the player in ([`accounts`]).

use std::io::Write as _;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use darner_session::StoryCharacter;
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::accounts::Store;
mod delegation;
mod local;

const INFO: &[u8] = b"darner-auth-1";
/// How long a ticket holds.
pub const TICKET_LIFE: Duration = Duration::from_secs(24 * 60 * 60);

/// Who Discord says a token belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscordUser {
    pub id: u64,
    /// The display name, or the username when there is none.
    pub name: String,
}

/// Asks Discord who a token belongs to. [`discord_user`] in the server;
/// a stand-in in tests.
pub type Verify = fn(&str) -> anyhow::Result<DiscordUser>;

pub struct Auth {
    local:local::Login,
    grants:std::sync::Mutex<delegation::Grants>,
    broker:std::sync::OnceLock<delegation::Broker>,
    store: Store,
    secret: StaticSecret,
    verify: Verify,
}

impl Auth {
    pub fn new(store: Store, verify: Verify) -> anyhow::Result<Self> {
        let secret = StaticSecret::from(store.auth_secret()?);
        Ok(Self { store, secret, verify,local:local::Login::new()?,grants:std::sync::Mutex::default(),broker:std::sync::OnceLock::new() })
    }
    /// Production sign-in uses local accounts or broker grants, never Discord.
    pub fn local_accounts(store:Store)->anyhow::Result<Self>{Self::new(store,|_|anyhow::bail!("external bearer-token login is disabled"))}

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// This server's public key, for the launcher's settings.
    pub fn public_key(&self) -> String {
        hex(PublicKey::from(&self.secret).as_bytes())
    }
    pub(crate) fn launcher_cipher(&self, theirs:[u8;32])->Result<ChaCha20Poly1305,darner_session::Error> {
        let theirs=PublicKey::from(theirs);
        let shared=self.secret.diffie_hellman(&theirs);
        let mut salt=Vec::with_capacity(64);
        salt.extend_from_slice(theirs.as_bytes());salt.extend_from_slice(PublicKey::from(&self.secret).as_bytes());
        let mut key=[0;32];
        Hkdf::<Sha256>::new(Some(&salt),shared.as_bytes()).expand(b"leonida-launcher-presence-1",&mut key).map_err(|_|darner_session::Error::Launcher)?;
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
        let (Some("AUTH"), Some(version), Some(theirs), Some(nonce), Some(sealed), None) =
            (fields.next(), fields.next(), fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(Refused("frame"));
        };
        if version != "1" {
            return Err(Refused("version"));
        }
        let theirs: [u8; 32] = unhex(theirs).and_then(|b| b.try_into().ok()).ok_or(Refused("frame"))?;
        let nonce: [u8; 12] = unhex(nonce).and_then(|b| b.try_into().ok()).ok_or(Refused("frame"))?;
        let sealed = unhex(sealed).ok_or(Refused("frame"))?;
        let cipher = cipher(&self.secret, &PublicKey::from(theirs));
        let token = cipher.decrypt(Nonce::from_slice(&nonce), sealed.as_slice()).map_err(|_| Refused("sealed"))?;
        let token = String::from_utf8(token).map_err(|_| Refused("sealed"))?;
        if token.is_empty() || token.len() > 256 || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Refused("sealed"));
        }
        let user = (if token.starts_with("g1."){self.resolve_grant(&token)}else{(self.verify)(&token)}).map_err(|error| {
            eprintln!("Discord did not confirm a sign-in: {error:#}");
            Refused("discord")
        })?;
        let now = now();
        let profile = self.store.sign_in(user.id, &user.name, now).map_err(|error| {
            eprintln!("Could not keep a profile: {error:#}");
            Refused("server")
        })?;
        if self.store.is_banned(profile.id).map_err(|_|Refused("server"))? { return Err(Refused("banned")); }
        let key = self.store.ticket_key().map_err(|_| Refused("server"))?;
        let ticket = key.issue(profile.id, now + TICKET_LIFE.as_secs());
        let reply = format!("{ticket}\t{}\t{}", profile.name, StoryCharacter::wire(profile.character));
        let mut nonce = [0; 12];
        getrandom::fill(&mut nonce).map_err(|_| Refused("server"))?;
        let sealed = cipher.encrypt(Nonce::from_slice(&nonce), reply.as_bytes()).map_err(|_| Refused("server"))?;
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
    Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes()).expand(INFO, &mut key).expect("32 bytes is a valid HKDF length");
    ChaCha20Poly1305::new(&key.into())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Ask Discord who `token` belongs to, with the system's curl (the token
/// goes on curl's standard input, never its command line).
pub fn discord_user(token: &str) -> anyhow::Result<DiscordUser> {
    let mut curl = Command::new("curl")
        .args(["-sS", "--fail", "--max-time", "10", "--proto", "=https", "-H", "@-", "https://discord.com/api/v10/users/@me"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("running curl")?;
    curl.stdin.take().context("curl input")?.write_all(format!("Authorization: Bearer {token}\n").as_bytes())?;
    let output = curl.wait_with_output()?;
    if !output.status.success() {
        bail!("Discord refused the token ({})", String::from_utf8_lossy(&output.stderr).trim());
    }
    parse_user(&output.stdout)
}

fn parse_user(body: &[u8]) -> anyhow::Result<DiscordUser> {
    let user: serde_json::Value = serde_json::from_slice(body).context("Discord's answer")?;
    let id = user["id"].as_str().and_then(|id| id.parse().ok()).context("no account id")?;
    let name = user["global_name"]
        .as_str()
        .filter(|n| !n.trim().is_empty())
        .or_else(|| user["username"].as_str())
        .context("no account name")?;
    Ok(DiscordUser { id, name: name.to_owned() })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || text.len() > 1024 {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(token: &str) -> anyhow::Result<DiscordUser> {
        match token {
            "good-token" => Ok(DiscordUser { id: 77, name: "Autumn Leaf".into() }),
            _ => bail!("unknown token"),
        }
    }

    /// The launcher's side, as `desktop/server-auth.cjs` does it.
    fn request(server: &str, token: &str) -> (String, ChaCha20Poly1305) {
        let server = PublicKey::from(<[u8; 32]>::try_from(unhex(server).unwrap()).unwrap());
        let mine = StaticSecret::from([9; 32]);
        let mut salt = PublicKey::from(&mine).as_bytes().to_vec();
        salt.extend_from_slice(server.as_bytes());
        let mut key = [0; 32];
        Hkdf::<Sha256>::new(Some(&salt), mine.diffie_hellman(&server).as_bytes()).expand(INFO, &mut key).unwrap();
        let cipher = ChaCha20Poly1305::new(&key.into());
        let nonce = [1; 12];
        let sealed = cipher.encrypt(Nonce::from_slice(&nonce), token.as_bytes()).unwrap();
        (format!("AUTH 1 {} {} {}", hex(PublicKey::from(&mine).as_bytes()), hex(&nonce), hex(&sealed)), cipher)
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
        Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes()).expand(INFO, &mut key).unwrap();
        assert_eq!(ChaCha20Poly1305::new(&key.into()).decrypt(nonce, sealed.as_slice()).unwrap(), b"x");
    }

    #[test]
    fn a_confirmed_token_gets_a_sealed_ticket() {
        let auth = Auth::new(Store::in_memory(), fake).unwrap();
        let (frame, cipher) = request(&auth.public_key(), "good-token");
        let answer = auth.answer(&frame);
        let mut fields = answer.split(' ');
        assert_eq!(fields.next(), Some("TICKET"));
        let nonce = unhex(fields.next().unwrap()).unwrap();
        let sealed = unhex(fields.next().unwrap()).unwrap();
        let reply = String::from_utf8(cipher.decrypt(Nonce::from_slice(&nonce), sealed.as_slice()).unwrap()).unwrap();
        let mut parts = reply.split('\t');
        let ticket = parts.next().unwrap();
        assert_eq!((parts.next(), parts.next()), (Some("Autumn_Leaf"), Some("-")));
        assert_eq!(auth.store().ticket_key().unwrap().check(ticket, now()), Ok(77));
    }

    #[test]
    fn refusals_say_why() {
        let auth = Auth::new(Store::in_memory(), fake).unwrap();
        let (frame, _) = request(&auth.public_key(), "bad-token");
        assert_eq!(auth.answer(&frame), "ERROR discord");
        let other = Auth::new(Store::in_memory(), fake).unwrap();
        let (frame, _) = request(&other.public_key(), "good-token");
        assert_eq!(auth.answer(&frame), "ERROR sealed", "sealed for another server");
        assert_eq!(auth.answer("AUTH 2 aa bb cc"), "ERROR version");
        assert_eq!(auth.answer("AUTH 1 zz"), "ERROR frame");
    }

    #[test]
    fn discord_answers_are_read() {
        let user = parse_user(br#"{"id":"123456789012345678","username":"leaf","global_name":"Autumn"}"#).unwrap();
        assert_eq!(user, DiscordUser { id: 123_456_789_012_345_678, name: "Autumn".into() });
        let user = parse_user(br#"{"id":"1","username":"leaf","global_name":null}"#).unwrap();
        assert_eq!(user.name, "leaf");
        assert!(parse_user(b"{}").is_err());
    }
}
