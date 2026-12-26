// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Checking the portal's join tickets.
//!
//! The launcher is signed in to the ROME VI portal (its own OAuth 2.0 server). To join, it asks
//! the portal for a join ticket for this server: a compact JWS (`alg` EdDSA, `typ`
//! `romevi-join+jwt`) whose `aud` is this server's sign-in key, valid for a minute. This module
//! checks it: the signature against the portal's published keys (`/api/v1/oauth/jwks`), the
//! issuer, the audience, the time, and that the ticket was not used before. No token that works
//! on the portal ever reaches the server.
//!
//! The keys are fetched on start and kept in the profile database, so a restart without the
//! portal still checks tickets; an unknown key id fetches them again (at most once a minute).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::Value;

use crate::store::accounts::Store;

pub const TICKET_TYPE: &str = "romevi-join+jwt";
/// The portal players sign in with, unless server.toml names another.
pub const DEFAULT_PORTAL: &str = "https://portal.romevi.net";
/// Clock difference tolerated between the portal and this server.
const LEEWAY: u64 = 60;
const REFETCH_GAP: Duration = Duration::from_secs(60);
const MAX_TICKET: usize = 4096;
const MAX_SEEN: usize = 16384;
/// The longest a ticket may be valid, from issued to expiry, in seconds.
const MAX_LIFETIME: u64 = 600;
/// The longest account id and ticket id, in characters.
const MAX_ID: usize = 64;
/// An Ed25519 public key, in bytes.
const PUBLIC_KEY_LEN: usize = 32;
/// How long fetching the portal's key set may take.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// The largest key set read, in bytes.
const MAX_KEY_SET: u64 = 64 * 1024;

type Fetch = Box<dyn Fn() -> anyhow::Result<Vec<(String, [u8; PUBLIC_KEY_LEN])>> + Send + Sync>;

/// A portal account a ticket vouched for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// The portal's account id.
    pub id: String,
    /// The server (its portal id) this is a session of ROME VI's own tests on, when the ticket
    /// says so.
    pub(crate) test_on: Option<String>,
    /// What it says of the player's PC.
    pub(crate) proof: super::door::Proof,
}

pub struct PortalKeys {
    issuer: String,
    keys: Mutex<BTreeMap<String, [u8; PUBLIC_KEY_LEN]>>,
    fetch: Option<Fetch>,
    fetched: Mutex<Option<Instant>>,
    /// Ticket ids taken, with when they run out.
    seen: Mutex<BTreeMap<String, u64>>,
}

impl PortalKeys {
    /// Keys from the portal at `url`, kept in `store` for starts without it.
    pub fn online(url: &str, store: &Store) -> Self {
        let issuer = url.trim().trim_end_matches('/').to_owned();
        let jwks = format!("{issuer}/api/v1/oauth/jwks");
        let fetch: Fetch = Box::new(move || fetch_keys(&jwks));
        let this = Self::new(issuer, Some(fetch));
        match this.refetch() {
            Ok(keys) => {
                let kept: BTreeMap<&String, String> =
                    keys.iter().map(|(kid, x)| (kid, hex(x))).collect();
                if let Err(error) = serde_json::to_vec(&kept)
                    .map_err(anyhow::Error::from)
                    .and_then(|text| store.save_portal_keys(&text))
                {
                    warn!(
                        "player",
                        "could not keep the portal's sign-in keys: {error:#}"
                    );
                }
            }
            Err(error) => {
                let kept: Vec<(String, [u8; PUBLIC_KEY_LEN])> = store
                    .portal_keys()
                    .ok()
                    .flatten()
                    .and_then(|bytes| {
                        serde_json::from_slice::<BTreeMap<String, String>>(&bytes).ok()
                    })
                    .into_iter()
                    .flatten()
                    .filter_map(|(kid, x)| Some((kid, unhex32(&x)?)))
                    .collect();
                warn!(
                    "player",
                    "could not fetch the portal's sign-in keys ({error:#}); using {} kept from an earlier start",
                    kept.len()
                );
                this.keys
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .extend(kept);
            }
        }
        this
    }

    /// A fixed key set (tests, or a portal reached some other way).
    pub fn fixed(issuer: &str, keys: Vec<(String, [u8; PUBLIC_KEY_LEN])>) -> Self {
        let this = Self::new(issuer.trim().trim_end_matches('/').to_owned(), None);
        this.keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(keys);
        this
    }

    fn new(issuer: String, fetch: Option<Fetch>) -> Self {
        Self {
            issuer,
            keys: Mutex::default(),
            fetch,
            fetched: Mutex::new(None),
            seen: Mutex::default(),
        }
    }

    /// The portal tickets must come from.
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    fn refetch(&self) -> anyhow::Result<Vec<(String, [u8; PUBLIC_KEY_LEN])>> {
        let fetch = self
            .fetch
            .as_ref()
            .context("no portal to fetch keys from")?;
        {
            let mut fetched = self.fetched.lock().unwrap_or_else(|e| e.into_inner());
            if fetched.is_some_and(|at| at.elapsed() < REFETCH_GAP) {
                bail!("fetched a moment ago");
            }
            *fetched = Some(Instant::now());
        }
        let keys = fetch()?;
        self.keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(keys.iter().cloned());
        Ok(keys)
    }

    fn key(&self, kid: &str) -> Option<[u8; PUBLIC_KEY_LEN]> {
        if let Some(key) = self.keys.lock().unwrap_or_else(|e| e.into_inner()).get(kid) {
            return Some(*key);
        }
        if let Err(error) = self.refetch() {
            warn!(
                "player",
                "a sign-in names an unknown portal key; fetching the keys again failed: {error:#}"
            );
        }
        self.keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(kid)
            .copied()
    }

    /// The account `ticket` vouches for at this server (sign-in key `audience`, hex), once.
    /// A ticket the portal made for a server key (its `key` claim) must name `server_key`, this
    /// server's; one without the claim is taken. `Err` is a short reason for the launcher.
    pub fn verify(
        &self,
        ticket: &str,
        audience: &str,
        server_key: Option<&str>,
        now: u64,
    ) -> Result<Account, &'static str> {
        let claims = self.signed_claims(ticket)?;
        let expires = self.check_claims(&claims, audience, server_key, now)?;
        let (account, jti) = account_of(&claims)?;
        self.take_once(jti, expires, now)?;
        Ok(account)
    }

    /// The claims of `ticket`, once its form, its header and its signature by one of the
    /// portal's keys are checked.
    fn signed_claims(&self, ticket: &str) -> Result<Value, &'static str> {
        if ticket.len() > MAX_TICKET {
            return Err("ticket");
        }
        let mut parts = ticket.split('.');
        let (Some(header), Some(claims), Some(signature), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err("ticket");
        };
        let header: Value = decode(header).ok_or("ticket")?;
        if header["alg"] != "EdDSA" || header["typ"] != TICKET_TYPE {
            return Err("ticket");
        }
        let kid = header["kid"].as_str().ok_or("ticket")?;
        let key = self.key(kid).ok_or("portal-key")?;
        let signature = URL_SAFE_NO_PAD
            .decode(signature)
            .ok()
            .and_then(|s| Signature::from_slice(&s).ok())
            .ok_or("ticket")?;
        let signed = &ticket[..ticket.rfind('.').unwrap_or(0)];
        VerifyingKey::from_bytes(&key)
            .and_then(|key| key.verify_strict(signed.as_bytes(), &signature))
            .map_err(|_| "signature")?;
        decode(claims).ok_or("ticket")
    }

    /// Whether `claims` are this portal's for this server (`audience`, `server_key`) and valid at
    /// `now`: when the ticket expires, if they are.
    fn check_claims(
        &self,
        claims: &Value,
        audience: &str,
        server_key: Option<&str>,
        now: u64,
    ) -> Result<u64, &'static str> {
        if claims["iss"].as_str().map(|i| i.trim_end_matches('/')) != Some(self.issuer.as_str()) {
            return Err("issuer");
        }
        if !claims["aud"]
            .as_str()
            .is_some_and(|aud| aud.eq_ignore_ascii_case(audience))
        {
            return Err("audience");
        }
        // The portal names the key of the server it vouched for: another server's ticket.
        if !claims["key"].is_null()
            && !claims["key"]
                .as_str()
                .zip(server_key)
                .is_some_and(|(claimed, ours)| claimed.eq_ignore_ascii_case(ours))
        {
            return Err("audience");
        }
        let (Some(issued), Some(expires)) = (claims["iat"].as_u64(), claims["exp"].as_u64()) else {
            return Err("ticket");
        };
        if expires.saturating_add(LEEWAY) < now
            || issued > now.saturating_add(LEEWAY)
            || expires < issued
            || expires - issued > MAX_LIFETIME
        {
            return Err("expired");
        }
        Ok(expires)
    }

    /// Takes the ticket `jti` (running out at `expires`) once: a second time is a replay.
    fn take_once(&self, jti: &str, expires: u64, now: u64) -> Result<(), &'static str> {
        let mut seen = self.seen.lock().map_err(|_| "server")?;
        seen.retain(|_, until| until.saturating_add(LEEWAY) >= now);
        if seen.contains_key(jti) {
            return Err("replayed");
        }
        if seen.len() >= MAX_SEEN {
            return Err("busy");
        }
        seen.insert(jti.to_owned(), expires);
        Ok(())
    }
}

/// The account a ticket's `claims` name, and the ticket's id (`jti`). Nothing else it may say of the
/// player is read: their names come from the portal itself (`super::asking`).
fn account_of(claims: &Value) -> Result<(Account, &str), &'static str> {
    let id = claims["sub"]
        .as_str()
        .filter(|s| plain(s, MAX_ID))
        .ok_or("ticket")?;
    let jti = claims["jti"]
        .as_str()
        .filter(|s| plain(s, MAX_ID))
        .ok_or("ticket")?;
    let account = Account {
        id: id.to_owned(),
        test_on: (claims["project_test"] == Value::Bool(true))
            .then(|| claims["server"].as_str().map(str::to_owned))
            .flatten(),
        proof: super::door::Proof::of(claims),
    };
    Ok((account, jti))
}

fn plain(text: &str, max: usize) -> bool {
    !text.is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
}

fn decode(part: &str) -> Option<Value> {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).ok()?).ok()
}

fn fetch_keys(url: &str) -> anyhow::Result<Vec<(String, [u8; PUBLIC_KEY_LEN])>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(FETCH_TIMEOUT))
        .user_agent(concat!("romevi-server/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent.get(url).call().context("asking the portal")?;
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_KEY_SET)
        .read_to_vec()
        .context("reading the portal's key set")?;
    let set: Value = serde_json::from_slice(&body).context("reading the portal's key set")?;
    let keys: Vec<(String, [u8; PUBLIC_KEY_LEN])> = set["keys"]
        .as_array()
        .context("no keys in the portal's key set")?
        .iter()
        .filter(|k| k["kty"] == "OKP" && k["crv"] == "Ed25519")
        .filter_map(|k| {
            let kid = k["kid"].as_str()?.to_owned();
            let x: [u8; PUBLIC_KEY_LEN] = URL_SAFE_NO_PAD
                .decode(k["x"].as_str()?)
                .ok()?
                .try_into()
                .ok()?;
            Some((kid, x))
        })
        .collect();
    if keys.is_empty() {
        bail!("the portal published no Ed25519 keys");
    }
    Ok(keys)
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex32(text: &str) -> Option<[u8; PUBLIC_KEY_LEN]> {
    if text.len() != PUBLIC_KEY_LEN * 2 {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..PUBLIC_KEY_LEN * 2)
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect();
    bytes?.try_into().ok()
}

/// Tickets as the portal makes them, for tests.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use ed25519_dalek::{Signer as _, SigningKey};

    pub const ISSUER: &str = "https://portal.test";
    pub const ACCOUNT: &str = "0193a2b4-0000-7000-8000-000000000077";

    fn signer() -> SigningKey {
        SigningKey::from_bytes(&[3; 32])
    }

    pub fn keys() -> PortalKeys {
        PortalKeys::fixed(
            ISSUER,
            vec![("k1".into(), signer().verifying_key().to_bytes())],
        )
    }

    pub fn ticket(claims: &Value) -> String {
        let header = serde_json::json!({ "alg": "EdDSA", "typ": TICKET_TYPE, "kid": "k1" });
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let signature = signer().sign(input.as_bytes());
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }

    /// What the portal says of whoever is asked for.
    struct Everybody;

    impl crate::identity::auth::asking::Source for Everybody {
        fn names(
            &self,
            accounts: &[String],
        ) -> Result<crate::identity::auth::asking::Found, String> {
            let names = crate::identity::auth::names::Proved {
                username: "autumn".into(),
                nickname: "Autumn Leaf".into(),
                avatar: None,
            };
            Ok(accounts
                .iter()
                .map(|account| (account.clone(), names.clone()))
                .collect())
        }
    }

    /// Sign-in with [`keys`] and a portal that knows everybody.
    pub fn auth(store: Store) -> anyhow::Result<crate::identity::auth::Auth> {
        let auth = crate::identity::auth::Auth::new(store, keys())?;
        auth.asker.ask_of(std::sync::Arc::new(Everybody));
        Ok(auth)
    }

    pub fn claims(audience: &str, now: u64, jti: &str) -> Value {
        serde_json::json!({ "iss": ISSUER, "aud": audience, "sub": ACCOUNT, "iat": now, "exp": now + 60, "jti": jti })
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    const AUD: &str = "aa00aa00aa00aa00aa00aa00aa00aa00aa00aa00aa00aa00aa00aa00aa00aa00";

    #[test]
    fn a_ticket_for_this_server_is_taken_once() {
        let keys = keys();
        let ticket = ticket(&claims(AUD, 1000, "one"));
        let account = keys.verify(&ticket, AUD, None, 1010).unwrap();
        assert_eq!(
            account,
            Account {
                test_on: None,
                proof: Default::default(),
                id: ACCOUNT.into(),
            }
        );
        assert_eq!(keys.verify(&ticket, AUD, None, 1011), Err("replayed"));
    }

    /// What the portal once signed into tickets, or a changed launcher would like to: the account alone
    /// is read when the portal signed it, and nothing at all when it did not.
    #[test]
    fn what_a_ticket_says_of_the_player_beside_who_they_are_counts_for_nothing() {
        let extras = [
            ("name", "admin"),
            ("nickname", "Admin"),
            ("preferred_username", "admin"),
            ("picture", "https://evil.example/a.png"),
            ("roles", "staff"),
            ("trusted", "yes"),
            ("email", "a@b.c"),
            ("about", "Me"),
        ];
        let keys = keys();
        let plain = keys.verify(&ticket(&claims(AUD, 1000, "plain")), AUD, None, 1000);
        for (field, value) in extras {
            let mut signed = claims(AUD, 1000, field);
            signed[field] = value.into();
            let account = keys.verify(&ticket(&signed), AUD, None, 1000);
            assert_eq!(account, plain, "{field}");
            // The same claim put in after the portal signed.
            let honest = ticket(&claims(AUD, 1000, "honest"));
            let mut parts: Vec<String> = honest.split('.').map(str::to_owned).collect();
            parts[1] = URL_SAFE_NO_PAD.encode(signed.to_string());
            let forged = keys.verify(&parts.join("."), AUD, None, 1000);
            assert_eq!(forged, Err("signature"), "{field}");
        }
    }

    #[test]
    fn other_servers_issuers_times_and_forgeries_are_refused() {
        let keys = keys();
        assert_eq!(
            keys.verify(
                &ticket(&claims(&"bb".repeat(32), 1000, "a")),
                AUD,
                None,
                1000
            ),
            Err("audience")
        );
        let mut other_issuer = claims(AUD, 1000, "b");
        other_issuer["iss"] = "https://evil.example".into();
        assert_eq!(
            keys.verify(&ticket(&other_issuer), AUD, None, 1000),
            Err("issuer")
        );
        assert_eq!(
            keys.verify(
                &ticket(&claims(AUD, 1000, "c")),
                AUD,
                None,
                1000 + 60 + LEEWAY + 1
            ),
            Err("expired")
        );
        // Claims changed after signing.
        let good = ticket(&claims(AUD, 1000, "d"));
        let mut parts: Vec<String> = good.split('.').map(str::to_owned).collect();
        let mut changed = claims(AUD, 1000, "d");
        changed["sub"] = "someone-else".into();
        parts[1] = URL_SAFE_NO_PAD.encode(changed.to_string());
        assert_eq!(
            keys.verify(&parts.join("."), AUD, None, 1000),
            Err("signature")
        );
        // A key the portal never published under that id.
        let stranger = ed25519_dalek::SigningKey::from_bytes(&[9; 32])
            .verifying_key()
            .to_bytes();
        let stranger = PortalKeys::fixed(ISSUER, vec![("k1".into(), stranger)]);
        assert_eq!(
            stranger.verify(&ticket(&claims(AUD, 1000, "e")), AUD, None, 1000),
            Err("signature")
        );
        assert_eq!(keys.verify("nonsense", AUD, None, 1000), Err("ticket"));
    }

    #[test]
    fn a_ticket_for_another_server_key_is_refused() {
        let keys = keys();
        let ours = "cd".repeat(32);
        let with_key = |key: &str, jti: &str| {
            let mut claims = claims(AUD, 1000, jti);
            claims["key"] = key.into();
            ticket(&claims)
        };
        // The portal named this server's key (in any case): taken.
        assert!(
            keys.verify(&with_key(&ours, "f"), AUD, Some(&ours), 1000)
                .is_ok()
        );
        assert!(
            keys.verify(&with_key(&ours.to_uppercase(), "g"), AUD, Some(&ours), 1000)
                .is_ok()
        );
        // Another key, a key that is not text, or a server that has none: refused.
        assert_eq!(
            keys.verify(&with_key(&"ef".repeat(32), "h"), AUD, Some(&ours), 1000),
            Err("audience")
        );
        let mut number = claims(AUD, 1000, "i");
        number["key"] = 7.into();
        assert_eq!(
            keys.verify(&ticket(&number), AUD, Some(&ours), 1000),
            Err("audience")
        );
        assert_eq!(
            keys.verify(&with_key(&ours, "j"), AUD, None, 1000),
            Err("audience")
        );
        // No claim: the portal vouched for no key, and the ticket is taken as before.
        assert!(
            keys.verify(&ticket(&claims(AUD, 1000, "k")), AUD, Some(&ours), 1000)
                .is_ok()
        );
    }
}
