//! The ROME VI portal: the license lease that lets this server run and puts it in the server
//! list, and the protected assets assigned to it.
//!
//! A license key runs one server at a time. On start the server opens a lease with a random
//! instance id, renews it every `heartbeat_seconds` with its player count, and releases it on
//! shutdown. A lease that is not renewed expires after `lease_seconds`; a server that loses its
//! lease to another instance stops. Assets are decrypted in memory and never written to disk.
use std::{
    collections::BTreeMap,
    io::Read,
    net::IpAddr,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit, Payload},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::{Server, resources::Assets};

const LICENSE_PREFIX: &str = "romevi_sk_";
/// Responses other than packages are small; packages are capped like portal uploads.
const MAX_REPLY: u64 = 1 << 20;
const MAX_PACKAGE: u64 = 64 << 20;
const MAX_ASSET_FILES: usize = 2000;

/// What the portal said no to, when it answered.
#[derive(Debug)]
pub enum PortalError {
    /// Another server holds this license's lease.
    InUse,
    /// This server's lease expired or was taken over: open a new one.
    LeaseLost,
    /// Any other refusal: the license is unknown, rotated, the owner is disabled, ...
    Refused { status: u16, code: String, message: String },
    /// No answer: network, TLS or a portal outage. Worth retrying.
    Unavailable(String),
}

impl std::fmt::Display for PortalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InUse => f.write_str("this license key is already running another server"),
            Self::LeaseLost => f.write_str("the license lease was lost"),
            Self::Refused { message, code, .. } => write!(f, "the portal refused: {message} ({code})"),
            Self::Unavailable(why) => write!(f, "the portal is unreachable: {why}"),
        }
    }
}

impl std::error::Error for PortalError {}

/// What the server tells the portal when it opens its lease.
#[derive(Debug, Clone)]
pub struct Report {
    pub hostname: String,
    pub game_mode: String,
    pub version: String,
    /// The game port players connect to.
    pub port: u16,
    pub max_players: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct Lease {
    pub lease: Duration,
    pub heartbeat: Duration,
    /// The most players the owner's plan allows.
    pub max_players: usize,
}

#[derive(Debug, Clone)]
pub struct AssignedAsset {
    pub name: String,
    pub version_id: String,
    pub version: i64,
    pub sha256: String,
}

pub struct Portal {
    agent: ureq::Agent,
    base: String,
    authorization: Zeroizing<String>,
    instance: String,
}

impl Portal {
    /// `url` is the portal's origin (https; http only for a loopback address in development).
    pub fn new(url: &str, license_key: &str) -> anyhow::Result<Self> {
        let base = url.trim().trim_end_matches('/').to_owned();
        let host = base
            .strip_prefix("https://")
            .or_else(|| base.strip_prefix("http://"))
            .context("portal_url must start with https://")?;
        let host = host.split('/').next().unwrap_or_default();
        if host.is_empty() || base.contains(['?', '#', ' ']) {
            bail!("portal_url must be the portal's address, like https://portal.romevi.net");
        }
        if base.starts_with("http://") && !loopback(host) {
            bail!("portal_url must use https:// (http:// only for a local portal)");
        }
        let key = license_key.trim();
        if !key.starts_with(LICENSE_PREFIX) || key.len() > 96 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            bail!("license_key is not a ROME VI license key (it starts with {LICENSE_PREFIX})");
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .timeout_connect(Some(Duration::from_secs(8)))
            .http_status_as_error(false)
            // Package downloads redirect to storage; that hop must not carry the license.
            .max_redirects(0)
            .user_agent(concat!("romevi-server/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Ok(Self { agent, base, authorization: Zeroizing::new(format!("License {key}")), instance: instance_id() })
    }

    /// Opens this server's lease. `InUse` while another server runs on the key.
    pub fn start(&self, report: &Report, players: usize) -> Result<Lease, PortalError> {
        let body = json!({
            "instance_id": self.instance,
            "port": report.port,
            "hostname": report.hostname,
            "game_mode": report.game_mode,
            "version": report.version,
            "players": players,
            "max_players": report.max_players,
        });
        lease(&self.post("/api/v1/game/session", &body)?)
    }

    /// Renews the lease. `LeaseLost` means it expired or another server took it.
    pub fn heartbeat(&self, players: usize, max_players: usize) -> Result<Lease, PortalError> {
        let body = json!({ "instance_id": self.instance, "players": players, "max_players": max_players });
        lease(&self.post("/api/v1/game/heartbeat", &body)?)
    }

    /// Ends the lease so the key is free at once; otherwise it expires on its own.
    pub fn release(&self) {
        if let Err(error) = self.post("/api/v1/game/release", &json!({ "instance_id": self.instance })) {
            eprintln!("Releasing the license lease: {error}");
        }
    }

    /// The newest version of each asset assigned to this server.
    pub fn assets(&self) -> Result<Vec<AssignedAsset>, PortalError> {
        let reply = self.get_json("/api/v1/game/assets")?;
        let rows = reply.as_array().ok_or_else(|| unexpected("asset list"))?;
        rows.iter()
            .map(|row| {
                let text = |key: &str| row.get(key).and_then(Value::as_str).map(str::to_owned).ok_or_else(|| unexpected(key));
                Ok(AssignedAsset {
                    name: text("name")?,
                    version_id: text("version_id")?,
                    version: row.get("version").and_then(Value::as_i64).unwrap_or_default(),
                    sha256: text("sha256")?,
                })
            })
            .collect()
    }

    /// Fetches, decrypts and unpacks one asset: its files, by path.
    pub fn fetch(&self, asset: &AssignedAsset) -> anyhow::Result<BTreeMap<String, Vec<u8>>> {
        if !asset.version_id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') || asset.version_id.len() != 36 {
            bail!("the portal sent an invalid version id");
        }
        let secret = x25519_dalek::StaticSecret::random_from_rng(&mut Rng);
        let public = x25519_dalek::PublicKey::from(&secret);
        let reply = self.post(
            &format!("/api/v1/game/assets/{}/key", asset.version_id),
            &json!({ "instance_id": self.instance, "public_key": STANDARD.encode(public.as_bytes()) }),
        )?;
        let sealed = reply
            .get("sealed_key")
            .and_then(Value::as_str)
            .and_then(|s| STANDARD.decode(s).ok())
            .context("the portal sent no asset key")?;
        let key_context = format!("romevi-asset-key:{}", asset.version_id);
        let key = open_from(&secret, public.as_bytes(), &sealed, key_context.as_bytes())?;
        let key: [u8; 32] = key.as_slice().try_into().context("asset key length")?;
        let package = self.package(&asset.version_id)?;
        let package_context = format!("romevi-asset-package:{}", asset.version_id);
        let zip = open(&key, &package, package_context.as_bytes()).context("decrypting the asset")?;
        let digest = hex(&Sha256::digest(&zip[..]));
        if !digest.eq_ignore_ascii_case(&asset.sha256) {
            bail!("the asset does not match its checksum");
        }
        unpack(&zip)
    }

    fn package(&self, version_id: &str) -> anyhow::Result<Vec<u8>> {
        let url = format!("{}/api/v1/game/assets/{version_id}/package", self.base);
        let mut response = self
            .agent
            .get(&url)
            .header("authorization", self.authorization.as_str())
            .header("x-romevi-instance", &self.instance)
            .call()
            .map_err(|e| PortalError::Unavailable(e.to_string()))?;
        let status = response.status().as_u16();
        if (300..400).contains(&status) {
            // A short-lived storage link: fetched without the license.
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .context("redirect without a location")?
                .to_owned();
            if !location.starts_with("https://") && !location.starts_with("http://127.0.0.1") {
                bail!("the portal redirected to a non-https address");
            }
            let mut response = self.agent.get(&location).call().map_err(|e| PortalError::Unavailable(e.to_string()))?;
            if response.status().as_u16() != 200 {
                bail!("storage answered {}", response.status());
            }
            return Ok(response.body_mut().with_config().limit(MAX_PACKAGE).read_to_vec()?);
        }
        if status != 200 {
            let body = response.body_mut().with_config().limit(MAX_REPLY).read_to_vec().unwrap_or_default();
            return Err(refusal(status, &body).into());
        }
        Ok(response.body_mut().with_config().limit(MAX_PACKAGE).read_to_vec()?)
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, PortalError> {
        let bytes = serde_json::to_vec(body).map_err(|e| PortalError::Unavailable(e.to_string()))?;
        let response = self
            .agent
            .post(format!("{}{path}", self.base))
            .header("authorization", self.authorization.as_str())
            .content_type("application/json")
            .send(&bytes[..]);
        reply(response)
    }

    fn get_json(&self, path: &str) -> Result<Value, PortalError> {
        let response = self
            .agent
            .get(format!("{}{path}", self.base))
            .header("authorization", self.authorization.as_str())
            .header("x-romevi-instance", &self.instance)
            .call();
        reply(response)
    }
}

fn reply(response: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, PortalError> {
    let mut response = response.map_err(|e| PortalError::Unavailable(e.to_string()))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_REPLY)
        .read_to_vec()
        .map_err(|e| PortalError::Unavailable(e.to_string()))?;
    match status {
        204 => Ok(Value::Null),
        200..=299 => serde_json::from_slice(&body).map_err(|_| unexpected("reply")),
        _ => Err(refusal(status, &body)),
    }
}

fn refusal(status: u16, body: &[u8]) -> PortalError {
    let error = serde_json::from_slice::<Value>(body).ok().and_then(|v| v.get("error").cloned()).unwrap_or(Value::Null);
    let code = error.get("code").and_then(Value::as_str).unwrap_or_default().to_owned();
    match code.as_str() {
        "license_in_use" => PortalError::InUse,
        "lease_lost" => PortalError::LeaseLost,
        _ if status >= 500 || status == 429 || status == 408 => PortalError::Unavailable(format!("status {status}")),
        _ => PortalError::Refused {
            status,
            message: error.get("message").and_then(Value::as_str).unwrap_or("no reason given").to_owned(),
            code,
        },
    }
}

fn unexpected(what: &str) -> PortalError {
    PortalError::Unavailable(format!("unexpected reply from the portal ({what})"))
}

fn lease(reply: &Value) -> Result<Lease, PortalError> {
    let seconds = |key: &str, default: u64| reply.get(key).and_then(Value::as_u64).unwrap_or(default).clamp(5, 3600);
    let heartbeat = seconds("heartbeat_seconds", 30);
    Ok(Lease {
        lease: Duration::from_secs(seconds("lease_seconds", 90)),
        heartbeat: Duration::from_secs(heartbeat),
        max_players: reply
            .get("max_players")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| unexpected("lease"))?,
    })
}

/// Opens the lease at startup. A previous run of this server that stopped without releasing it
/// holds the key until its lease expires, so `InUse` is retried for one lease period.
pub fn open_lease(portal: &Portal, report: &Report) -> anyhow::Result<Lease> {
    let started = Instant::now();
    let mut attempts = 0u32;
    loop {
        match portal.start(report, 0) {
            Ok(lease) => return Ok(lease),
            Err(PortalError::InUse) if started.elapsed() < Duration::from_secs(100) => {
                if attempts == 0 {
                    eprintln!("This license key is in use. If that was this server's last run, its lease ends within 90 seconds; waiting...");
                }
            }
            Err(PortalError::Unavailable(why)) if attempts < 5 => eprintln!("Portal unreachable ({why}); retrying"),
            Err(error) => return Err(error.into()),
        }
        attempts += 1;
        thread::sleep(Duration::from_secs(5));
    }
}

/// Fetches every asset assigned to this server, by resource name.
pub fn load_assets(portal: &Portal) -> anyhow::Result<Assets> {
    let mut assets = Assets::new();
    for asset in portal.assets()? {
        romevi_session::resource::validate_name(&asset.name).with_context(|| format!("asset name {}", asset.name))?;
        let files = portal.fetch(&asset).with_context(|| format!("asset {}", asset.name))?;
        println!("Protected asset {} v{} · {} files", asset.name, asset.version, files.len());
        assets.insert(asset.name, files);
    }
    Ok(assets)
}

impl Server {
    /// Renews the lease until this server is dropped. A lease lost to an outage is reopened;
    /// one taken by another server ends this process, since a key runs one server at a time.
    pub fn keep_lease(&self, portal: Arc<Portal>, report: Report, lease: Lease) -> std::io::Result<()> {
        let weak = Arc::downgrade(&self.shared);
        thread::Builder::new().name("romevi-portal-lease".into()).spawn(move || {
            let mut lease = lease;
            let mut renewed = Instant::now();
            let mut next = Instant::now() + lease.heartbeat;
            loop {
                thread::sleep(Duration::from_millis(250));
                let Some(shared) = weak.upgrade() else { break };
                if Instant::now() < next {
                    continue;
                }
                let (players, capacity) = match shared.public_info() {
                    Ok(info) => (info.players, info.capacity),
                    Err(_) => (0, report.max_players),
                };
                drop(shared);
                let result = match portal.heartbeat(players, capacity) {
                    Err(PortalError::LeaseLost) => {
                        eprintln!("License lease lost; reopening it");
                        portal.start(&report, players)
                    }
                    other => other,
                };
                match result {
                    Ok(fresh) => {
                        lease = fresh;
                        renewed = Instant::now();
                        next = renewed + lease.heartbeat;
                    }
                    Err(PortalError::InUse) => {
                        eprintln!("Another server is running on this license key; stopping.");
                        std::process::exit(3);
                    }
                    Err(error) => {
                        eprintln!("License heartbeat failed: {error}");
                        if renewed.elapsed() > lease.lease {
                            eprintln!("The lease has expired; this server is no longer listed until the portal answers.");
                        }
                        next = Instant::now() + Duration::from_secs(10).min(lease.heartbeat);
                    }
                }
            }
        })?;
        Ok(())
    }
}

/// A random UUID (version 4) for this run of the server.
fn instance_id() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("the operating system's random source");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex(&b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn loopback(host: &str) -> bool {
    let name = host.rsplit_once(':').filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit())).map_or(host, |(h, _)| h);
    let name = name.trim_start_matches('[').trim_end_matches(']');
    name.eq_ignore_ascii_case("localhost") || name.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// XChaCha20-Poly1305: nonce (24 bytes) ‖ ciphertext.
fn open(key: &[u8; 32], sealed: &[u8], context: &[u8]) -> anyhow::Result<Zeroizing<Vec<u8>>> {
    if sealed.len() < 24 + 16 {
        bail!("sealed data is too short");
    }
    let (nonce, ciphertext) = sealed.split_at(24);
    XChaCha20Poly1305::new(key.into())
        .decrypt(XNonce::from_slice(nonce), Payload { msg: ciphertext, aad: context })
        .map(Zeroizing::new)
        .map_err(|_| anyhow::anyhow!("authentication failed"))
}

/// Opens a key sealed to our X25519 key: sender public (32) ‖ nonce ‖ ciphertext, with the key
/// HKDF-SHA256(salt = sender ‖ recipient, info = "romevi-asset-key-1").
fn open_from(secret: &x25519_dalek::StaticSecret, own: &[u8; 32], sealed: &[u8], context: &[u8]) -> anyhow::Result<Zeroizing<Vec<u8>>> {
    let (sender, rest) = sealed.split_at_checked(32).context("sealed key is too short")?;
    let sender: [u8; 32] = sender.try_into()?;
    let shared = secret.diffie_hellman(&x25519_dalek::PublicKey::from(sender));
    if !shared.was_contributory() {
        bail!("invalid sender key");
    }
    let mut salt = [0u8; 64];
    salt[..32].copy_from_slice(&sender);
    salt[32..].copy_from_slice(own);
    let mut key = Zeroizing::new([0u8; 32]);
    hkdf::Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes())
        .expand(b"romevi-asset-key-1", &mut key[..])
        .map_err(|_| anyhow::anyhow!("key derivation"))?;
    open(&key, rest, context)
}

/// The resource's files from the package zip, with the same limits the resource loader applies.
fn unpack(zip: &[u8]) -> anyhow::Result<BTreeMap<String, Vec<u8>>> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).context("reading the asset package")?;
    if archive.len() > MAX_ASSET_FILES {
        bail!("the asset has too many files");
    }
    let mut files = BTreeMap::new();
    let mut total = 0usize;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        if entry.is_dir() {
            continue;
        }
        let path = entry.enclosed_name().context("an asset path leaves its folder")?;
        let path = path.to_str().context("asset path is not UTF-8")?.replace('\\', "/");
        romevi_session::resource::validate_path(&path).with_context(|| format!("asset file {path}"))?;
        let mut bytes = Vec::new();
        let limit = romevi_session::resource::MAX_FILE as u64 + 1;
        (&mut entry).take(limit).read_to_end(&mut bytes)?;
        if bytes.len() > romevi_session::resource::MAX_FILE {
            bail!("asset file {path} exceeds 1 MiB");
        }
        total += bytes.len();
        if total > MAX_PACKAGE as usize {
            bail!("the asset is too large");
        }
        files.insert(path, bytes);
    }
    if !files.contains_key("manifest.lua") {
        bail!("the asset has no manifest.lua");
    }
    Ok(files)
}

/// x25519-dalek wants a `rand_core` RNG; this one reads the operating system's.
struct Rng;

impl rand_core::RngCore for Rng {
    fn next_u32(&mut self) -> u32 {
        let mut b = [0; 4];
        self.fill_bytes(&mut b);
        u32::from_le_bytes(b)
    }
    fn next_u64(&mut self) -> u64 {
        let mut b = [0; 8];
        self.fill_bytes(&mut b);
        u64::from_le_bytes(b)
    }
    fn fill_bytes(&mut self, dest: &mut [u8]) {
        getrandom::fill(dest).expect("the operating system's random source");
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

impl rand_core::CryptoRng for Rng {}

#[cfg(test)]
mod tests {
    use super::*;

    /// The portal's `seal_to`, reproduced: proves both sides agree on the format.
    fn seal_to(recipient: &[u8; 32], secret: &[u8], context: &[u8]) -> Vec<u8> {
        let ephemeral = x25519_dalek::StaticSecret::random_from_rng(&mut Rng);
        let sender = x25519_dalek::PublicKey::from(&ephemeral);
        let shared = ephemeral.diffie_hellman(&x25519_dalek::PublicKey::from(*recipient));
        let mut salt = [0u8; 64];
        salt[..32].copy_from_slice(sender.as_bytes());
        salt[32..].copy_from_slice(recipient);
        let mut key = [0u8; 32];
        hkdf::Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes()).expand(b"romevi-asset-key-1", &mut key).unwrap();
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce).unwrap();
        let mut out = sender.as_bytes().to_vec();
        out.extend(nonce);
        out.extend(XChaCha20Poly1305::new((&key).into()).encrypt(XNonce::from_slice(&nonce), Payload { msg: secret, aad: context }).unwrap());
        out
    }

    #[test]
    fn sealed_keys_open_only_with_their_context() {
        let secret = x25519_dalek::StaticSecret::random_from_rng(&mut Rng);
        let public = x25519_dalek::PublicKey::from(&secret);
        let sealed = seal_to(public.as_bytes(), b"package key", b"romevi-asset-key:1");
        assert_eq!(&open_from(&secret, public.as_bytes(), &sealed, b"romevi-asset-key:1").unwrap()[..], b"package key");
        assert!(open_from(&secret, public.as_bytes(), &sealed, b"romevi-asset-key:2").is_err());
        let other = x25519_dalek::StaticSecret::random_from_rng(&mut Rng);
        assert!(open_from(&other, x25519_dalek::PublicKey::from(&other).as_bytes(), &sealed, b"romevi-asset-key:1").is_err());
    }

    #[test]
    fn configuration_is_checked() {
        assert!(Portal::new("https://portal.example.com/", "romevi_sk_abc").is_ok());
        assert!(Portal::new("http://127.0.0.1:8080", "romevi_sk_abc").is_ok());
        assert!(Portal::new("http://portal.example.com", "romevi_sk_abc").is_err());
        assert!(Portal::new("ftp://portal.example.com", "romevi_sk_abc").is_err());
        assert!(Portal::new("https://portal.example.com", "not-a-key").is_err());
    }

    #[test]
    fn refusals_are_classified() {
        assert!(matches!(refusal(409, br#"{"error":{"code":"license_in_use","message":"x"}}"#), PortalError::InUse));
        assert!(matches!(refusal(409, br#"{"error":{"code":"lease_lost","message":"x"}}"#), PortalError::LeaseLost));
        assert!(matches!(refusal(503, b"gateway"), PortalError::Unavailable(_)));
        assert!(matches!(refusal(401, br#"{"error":{"code":"license_invalid","message":"x"}}"#), PortalError::Refused { status: 401, .. }));
    }

    #[test]
    fn instance_ids_are_uuids() {
        let id = instance_id();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert_ne!(id, instance_id());
    }

    #[test]
    fn packages_unpack_within_limits() {
        use std::io::Write;
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        out.start_file("manifest.lua", options).unwrap();
        out.write_all(b"server_script 'server.lua'").unwrap();
        out.start_file("server.lua", options).unwrap();
        out.write_all(b"print(1)").unwrap();
        let zip = out.finish().unwrap().into_inner();
        let files = unpack(&zip).unwrap();
        assert_eq!(files.keys().collect::<Vec<_>>(), ["manifest.lua", "server.lua"]);

        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        out.start_file("../escape.lua", options).unwrap();
        out.write_all(b"x").unwrap();
        assert!(unpack(&out.finish().unwrap().into_inner()).is_err());
    }
}
