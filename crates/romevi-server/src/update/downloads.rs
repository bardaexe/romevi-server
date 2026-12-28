// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's Downloads: the newest server build of each channel, and its package. Release
//! builds are open to anyone, so no license key is sent for them. Dev builds are listed only to
//! servers whose license key's owner has the developer role, so for Dev the key goes with each
//! question to the portal (never to storage), in the `Authorization` header over https.
use std::time::Duration;

use anyhow::{Context, bail};
use serde_json::Value;
use zeroize::Zeroizing;

use super::options::DEV_CHANNEL;
use super::release::{Newest, Release, ReleaseSource, newest_in};
use super::signature::{self, RELEASE_KEYS};

/// The largest answer read other than a package, in bytes.
const MAX_REPLY: u64 = 4 << 20;
/// The largest server package taken, in bytes.
const MAX_PACKAGE: u64 = 512 << 20;
/// How long a question to the portal may take, and its connection.
const CALL_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// How long a package's download may take.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// The HTTP status of an answer read.
const OK: u16 = 200;
/// How many redirects a question without the license key may follow (ureq's default); one with
/// the key follows none.
const REDIRECTS: u32 = 10;
const NO_REDIRECTS: u32 = 0;
/// The only scheme the license key is sent over.
const HTTPS: &str = "https://";
/// The portal's error code when the Dev channel is asked for without the developer role.
const DEVELOPER_ONLY: &str = "developer_only";
/// The portal's error code for a license key it does not know (unknown or rotated).
const LICENSE_INVALID: &str = "license_invalid";

/// The portal refused a question: its HTTP status and error code. The portal's message is not
/// kept, so nothing the portal echoes reaches the log.
#[derive(Debug)]
struct Refused {
    status: u16,
    code: String,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.code.as_str() {
            LICENSE_INVALID => f.write_str(
                "the portal does not know this server's license key (unknown or rotated)",
            ),
            "" => write!(f, "the portal answered HTTP {}", self.status),
            code => write!(f, "the portal answered HTTP {} ({code})", self.status),
        }
    }
}

impl std::error::Error for Refused {}

/// The portal's Downloads page as a [`ReleaseSource`].
pub struct PortalDownloads {
    agent: ureq::Agent,
    origin: String,
    /// `License <key>`, sent only to the portal and only for Dev; none without a license key or
    /// when the portal is not reached over https (or http on this machine, a development portal).
    /// Never logged.
    authorization: Option<Zeroizing<String>>,
    /// The keys a build may be signed with.
    keys: Vec<String>,
}

impl PortalDownloads {
    /// The portal at `origin` (`https://portal.romevi.net`), asked with this server's
    /// `license_key` for the Dev channel.
    pub fn new(origin: &str, license_key: Option<&str>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .http_status_as_error(false)
            .user_agent(concat!("romevi-server/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        let origin = origin.trim().trim_end_matches('/').to_owned();
        let authorization = license_key
            .map(str::trim)
            .filter(|key| !key.is_empty() && (origin.starts_with(HTTPS) || loopback_http(&origin)))
            .map(|key| Zeroizing::new(format!("License {key}")));
        Self {
            agent,
            origin,
            authorization,
            keys: RELEASE_KEYS.iter().map(|key| (*key).to_owned()).collect(),
        }
    }

    /// The same, taking builds signed with `key` alone.
    #[cfg(test)]
    pub(crate) fn signed_with(self, key: String) -> Self {
        Self {
            keys: vec![key],
            ..self
        }
    }

    /// `GET` of `url` with `timeout`, its body read up to `limit` bytes; with the license key
    /// when `signed` and `url` is the portal's.
    fn get(
        &self,
        url: &str,
        timeout: Duration,
        limit: u64,
        signed: bool,
    ) -> anyhow::Result<Vec<u8>> {
        let key = self
            .authorization
            .as_ref()
            .filter(|_| signed && self.is_portal(url));
        let mut request = self
            .agent
            .get(url)
            .config()
            .timeout_global(Some(timeout))
            // The key never follows a redirect: the portal answers these questions directly.
            .max_redirects(if key.is_some() {
                NO_REDIRECTS
            } else {
                REDIRECTS
            })
            .build();
        if let Some(key) = key {
            request = request.header("authorization", key.as_str());
        }
        let mut response = request
            .call()
            .map_err(|error| anyhow::anyhow!("the portal is unreachable: {error}"))?;
        let status = response.status().as_u16();
        let body = response.body_mut().with_config().limit(limit).read_to_vec();
        if status != OK {
            let code = body
                .ok()
                .map(|bytes| error_code(&bytes))
                .unwrap_or_default();
            return Err(Refused { status, code }.into());
        }
        Ok(body?)
    }

    /// Whether `url` is on the portal (its origin, then a path).
    fn is_portal(&self, url: &str) -> bool {
        url.strip_prefix(self.origin.as_str())
            .is_some_and(|rest| rest.starts_with('/'))
    }

    fn json(&self, path: &str, signed: bool) -> anyhow::Result<Value> {
        let url = format!("{}{path}", self.origin);
        let bytes = self.get(&url, CALL_TIMEOUT, MAX_REPLY, signed)?;
        serde_json::from_slice(&bytes).context("the portal's answer is not JSON")
    }

    /// The download link of `release`'s file, made absolute: storage's own (https), or the
    /// portal's when storage gives none.
    fn link(&self, release: &Release, signed: bool) -> anyhow::Result<String> {
        let answer = self.json(&format!("/api/v1/downloads/{}", release.id), signed)?;
        let url = answer
            .get("url")
            .and_then(Value::as_str)
            .context("the portal gave no download link")?;
        if url.starts_with('/') {
            Ok(format!("{}{url}", self.origin))
        } else if url.starts_with(HTTPS) {
            Ok(url.to_owned())
        } else {
            bail!("the portal's download link is not https")
        }
    }

    /// The Dev channel's list, asked with the license key: [`Newest::DeveloperOnly`] when the
    /// portal says the key's owner is not a developer, or when there is no key to ask with.
    fn newest_dev(&self, platform: &str) -> anyhow::Result<Newest> {
        if self.authorization.is_none() {
            return Ok(Newest::DeveloperOnly);
        }
        match self.json(&format!("/api/v1/downloads?channel={DEV_CHANNEL}"), true) {
            Ok(list) => Ok(Newest::from(newest_in(&list, DEV_CHANNEL, platform))),
            Err(error) if is_developer_only(&error) => Ok(Newest::DeveloperOnly),
            Err(error) => Err(error),
        }
    }
}

/// Whether `origin` is http on this machine (a development portal), where the key may go
/// without https as it does to the portal's license API.
fn loopback_http(origin: &str) -> bool {
    let Some(host) = origin.strip_prefix("http://") else {
        return false;
    };
    let host = host.split('/').next().unwrap_or_default();
    let name = host
        .rsplit_once(':')
        .filter(|(_, port)| port.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(host, |(name, _)| name);
    let name = name.trim_start_matches('[').trim_end_matches(']');
    name.eq_ignore_ascii_case("localhost")
        || name
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

/// The error code of the portal's answer `{"error": {"code": "..."}}`; empty when there is none.
pub(super) fn error_code(body: &[u8]) -> String {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|answer| {
            answer
                .pointer("/error/code")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

/// Whether the portal refused because the Dev channel is for developers.
fn is_developer_only(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<Refused>()
        .is_some_and(|refused| refused.code == DEVELOPER_ONLY)
}

impl ReleaseSource for PortalDownloads {
    fn newest(&self, channel: &str, platform: &str) -> anyhow::Result<Newest> {
        if channel == DEV_CHANNEL {
            return self.newest_dev(platform);
        }
        let list = self.json("/api/v1/downloads", false)?;
        Ok(Newest::from(newest_in(&list, channel, platform)))
    }

    fn download(&self, release: &Release) -> anyhow::Result<Vec<u8>> {
        if release.size > MAX_PACKAGE {
            bail!(
                "the package is {} bytes, more than a server package may be",
                release.size
            );
        }
        let signed = release.channel == DEV_CHANNEL;
        // Before the package: what is not signed is not fetched.
        let answer = self.json(
            &format!("/api/v1/downloads/{}/manifest", release.id),
            signed,
        )?;
        let manifest = answer
            .get("manifest")
            .and_then(Value::as_str)
            .context("the portal has no signature for this build")?;
        signature::check(manifest, release, &self.keys)?;
        let url = self.link(release, signed)?;
        self.get(&url, DOWNLOAD_TIMEOUT, MAX_PACKAGE, signed)
    }
}
