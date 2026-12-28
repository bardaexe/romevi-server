// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server reads from the internet for its mods: only `https`, only from the sites mods
//! come from, redirects only among them, and never more than asked for.

use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use romevi_mods::judge::MAX_PACKAGE;

/// Where a mod's file may lie, for the server and for launchers alike.
const FILE_HOSTS: [&str; 5] = [
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "gitlab.com",
    "codeberg.org",
];
/// Where the server reads of mods.
const NEWS_HOSTS: [&str; 4] = [
    "api.github.com",
    "raw.githubusercontent.com",
    "api.vicemods6.com",
    "portwatch-vi.xyz",
];
const HTTPS: &str = "https://";
const HTTPS_PORT: &str = "443";
const MAX_REDIRECTS: usize = 5;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// How long an answer and a mod's file may take while the server only looks for newer versions.
const QUICK_ANSWER: Duration = Duration::from_secs(20);
const QUICK_FILE: Duration = Duration::from_secs(2 * 60);
const OK: u16 = 200;
const REDIRECT: std::ops::Range<u16> = 300..400;

/// The host of `address`, when it is plain `https`: no user, no password, no other port.
fn host_of(address: &str) -> anyhow::Result<String> {
    let rest = address.strip_prefix(HTTPS);
    let rest = rest.with_context(|| format!("{address} is no https address"))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let odd = address
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\');
    let (host, port) = host.split_once(':').unwrap_or((host, HTTPS_PORT));
    if odd || host.is_empty() || host.contains('@') || port != HTTPS_PORT {
        bail!("{address} is no plain https address");
    }
    Ok(host.to_ascii_lowercase())
}

/// Whether a mod's file may be fetched from `address`.
pub(crate) fn file_address(address: &str) -> anyhow::Result<()> {
    let host = host_of(address)?;
    if !FILE_HOSTS.contains(&host.as_str()) {
        bail!("mods are fetched only from {}", FILE_HOSTS.join(", "));
    }
    Ok(())
}

/// What reads the internet; the tests put a table in its place.
pub(crate) trait Web: Send + Sync {
    /// The bytes at `address`, at most `most` of them.
    fn read(&self, address: &str, most: u64) -> anyhow::Result<Vec<u8>>;
}

/// The internet.
pub(crate) struct Internet {
    agent: ureq::Agent,
    /// How long an answer may take, and a mod's file.
    answer: Duration,
    file: Duration,
    /// The portal's origin, where the block list lies.
    portal: String,
}

impl Internet {
    pub(crate) fn new(portal: &str) -> Self {
        Self::within(portal, TIMEOUT, TIMEOUT)
    }

    /// One that waits only a little: nothing hangs on its answers.
    pub(crate) fn quick(portal: &str) -> Self {
        Self::within(portal, QUICK_ANSWER, QUICK_FILE)
    }

    fn within(portal: &str, answer: Duration, file: Duration) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .http_status_as_error(false)
            // Followed here, each step checked.
            .max_redirects(0)
            .user_agent(concat!("romevi-server/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self {
            agent,
            answer,
            file,
            portal: portal.trim_end_matches('/').to_owned(),
        }
    }

    fn check(&self, address: &str) -> anyhow::Result<()> {
        let ours = address
            .strip_prefix(&self.portal)
            .is_some_and(|rest| rest.starts_with('/'));
        if ours {
            return Ok(());
        }
        let host = host_of(address)?;
        let known = FILE_HOSTS.contains(&host.as_str()) || NEWS_HOSTS.contains(&host.as_str());
        if !known {
            bail!("{host} is no place ROME VI reads mods from");
        }
        Ok(())
    }
}

impl Web for Internet {
    fn read(&self, address: &str, most: u64) -> anyhow::Result<Vec<u8>> {
        let mut address = address.to_owned();
        let limit = if most == MAX_PACKAGE {
            self.file
        } else {
            self.answer
        };
        for _ in 0..=MAX_REDIRECTS {
            self.check(&address)?;
            let host = host_of(&address).unwrap_or_else(|_| "the portal".to_owned());
            let mut response = self
                .agent
                .get(&address)
                .config()
                .timeout_global(Some(limit))
                .build()
                .call()
                .map_err(|error| anyhow!("{host} cannot be reached: {error}"))?;
            let status = response.status().as_u16();
            if REDIRECT.contains(&status) {
                let next = response.headers().get("location");
                let next = next.and_then(|value| value.to_str().ok());
                let next = next.with_context(|| format!("{host} answered HTTP {status}"))?;
                address = if next.starts_with('/') && !next.starts_with("//") {
                    format!("{HTTPS}{host}{next}")
                } else {
                    next.to_owned()
                };
                continue;
            }
            if status != OK {
                bail!("{host} answered HTTP {status}");
            }
            let body = response.body_mut().with_config().limit(most).read_to_vec();
            return body.with_context(|| format!("reading from {host}"));
        }
        bail!("{address} leads on too many times")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mod_is_fetched_only_over_plain_https_from_a_known_site() {
        file_address("https://github.com/a/b/releases/download/1/a.zip").unwrap();
        file_address("https://GitLab.com:443/a").unwrap();
        for bad in [
            "http://github.com/a",
            "https://github.com:8443/a",
            "https://me@github.com/a",
            "https://github.com.evil.example/a",
            "https://github.com\\@evil.example/a",
            "https://127.0.0.1/a",
            "https://github.com/a\n",
            "file:///etc/passwd",
            "",
        ] {
            assert!(file_address(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn news_come_only_from_the_places_mods_are_told_of() {
        let web = Internet::new("https://portal.example");
        web.check("https://portal.example/api/v1/mods/blocked")
            .unwrap();
        web.check("https://api.github.com/repos/a/b").unwrap();
        assert!(web.check("https://portal.example.evil.test/a").is_err());
        assert!(web.check("https://10.0.0.1/").is_err());
    }
}
