// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's Downloads: the newest server build of each channel, and its package. Both are
//! open to anyone, so no license key is sent.
use std::time::Duration;

use anyhow::{Context, bail};
use serde_json::Value;

use super::release::{Release, ReleaseSource, newest_in};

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

/// The portal's Downloads page as a [`ReleaseSource`].
pub struct PortalDownloads {
    agent: ureq::Agent,
    origin: String,
}

impl PortalDownloads {
    /// The portal at `origin` (`https://portal.romevi.net`).
    pub fn new(origin: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .http_status_as_error(false)
            .user_agent(concat!("romevi-server/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self {
            agent,
            origin: origin.trim().trim_end_matches('/').to_owned(),
        }
    }

    /// `GET` of `url` with `timeout`, its body read up to `limit` bytes.
    fn get(&self, url: &str, timeout: Duration, limit: u64) -> anyhow::Result<Vec<u8>> {
        let mut response = self
            .agent
            .get(url)
            .config()
            .timeout_global(Some(timeout))
            .build()
            .call()
            .map_err(|error| anyhow::anyhow!("the portal is unreachable: {error}"))?;
        let status = response.status().as_u16();
        if status != OK {
            bail!("the portal answered HTTP {status}");
        }
        Ok(response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()?)
    }

    fn json(&self, path: &str) -> anyhow::Result<Value> {
        let bytes = self.get(&format!("{}{path}", self.origin), CALL_TIMEOUT, MAX_REPLY)?;
        serde_json::from_slice(&bytes).context("the portal's answer is not JSON")
    }

    /// The download link of `release`'s file, made absolute: storage's own (https), or the
    /// portal's when storage gives none.
    fn link(&self, release: &Release) -> anyhow::Result<String> {
        let answer = self.json(&format!("/api/v1/downloads/{}", release.id))?;
        let url = answer
            .get("url")
            .and_then(Value::as_str)
            .context("the portal gave no download link")?;
        if url.starts_with('/') {
            Ok(format!("{}{url}", self.origin))
        } else if url.starts_with("https://") {
            Ok(url.to_owned())
        } else {
            bail!("the portal's download link is not https")
        }
    }
}

impl ReleaseSource for PortalDownloads {
    fn newest(&self, channel: &str, platform: &str) -> anyhow::Result<Option<Release>> {
        let list = self.json("/api/v1/downloads")?;
        Ok(newest_in(&list, channel, platform))
    }

    fn download(&self, release: &Release) -> anyhow::Result<Vec<u8>> {
        if release.size > MAX_PACKAGE {
            bail!(
                "the package is {} bytes, more than a server package may be",
                release.size
            );
        }
        let url = self.link(release)?;
        self.get(&url, DOWNLOAD_TIMEOUT, MAX_PACKAGE)
    }
}
