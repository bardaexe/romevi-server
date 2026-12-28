// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A server build on the portal's Downloads page, and where builds come from.
use serde_json::Value;

use super::options::build_number;

/// The product name of the dedicated server on the portal.
pub(super) const PRODUCT: &str = "server";
/// A SHA-256 in hex, in characters.
const SHA256_HEX_LEN: usize = 64;
/// The longest file id taken from the portal (a UUID is 36 characters).
const MAX_ID_LEN: usize = 64;

/// One server build's package on the portal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// The portal's id of the file: its download link is asked for by it.
    pub id: String,
    /// The build's number.
    pub build: u64,
    pub channel: String,
    /// `windows` or `linux`.
    pub platform: String,
    /// The package's size in bytes.
    pub size: u64,
    /// The package's SHA-256, lowercase hex.
    pub sha256: String,
}

/// What the portal answers when asked for a channel's newest build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Newest {
    /// The channel's newest build for the system.
    Build(Release),
    /// No build for the system on the channel yet.
    Nothing,
    /// The Dev channel, which this server may not follow: Dev needs a license key whose owner
    /// has the developer role, and this server's owner has not (or it has no key).
    DeveloperOnly,
}

impl From<Option<Release>> for Newest {
    fn from(found: Option<Release>) -> Self {
        found.map_or(Self::Nothing, Self::Build)
    }
}

/// Where server builds are found and fetched: the portal ([`super::PortalDownloads`]), or a
/// fake in the tests.
pub trait ReleaseSource: Send {
    /// The newest build of `channel` for `platform`, as the portal answers.
    fn newest(&self, channel: &str, platform: &str) -> anyhow::Result<Newest>;
    /// The package of `release`, whose signature was checked, as it is stored (its bytes are
    /// checked by [`super::stage`]).
    fn download(&self, release: &Release) -> anyhow::Result<Vec<u8>>;
}

/// The newest server build of `channel` for `platform` in the portal's list of downloads (each
/// product's newest per channel and system). Rows that are not a numbered server build are
/// skipped.
pub(crate) fn newest_in(list: &Value, channel: &str, platform: &str) -> Option<Release> {
    list.as_array()?
        .iter()
        .filter_map(release)
        .filter(|release| release.channel == channel && release.platform == platform)
        .max_by_key(|release| release.build)
}

/// One row of the list, when it is a numbered server build with a usable id and checksum.
fn release(row: &Value) -> Option<Release> {
    let text = |key: &str| row.get(key).and_then(Value::as_str);
    if text("product")? != PRODUCT {
        return None;
    }
    let id = text("id")?;
    let sha256 = text("sha256")?.to_ascii_lowercase();
    let id_ok = !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let sha_ok = sha256.len() == SHA256_HEX_LEN && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    if !id_ok || !sha_ok {
        return None;
    }
    Some(Release {
        id: id.to_owned(),
        build: build_number(text("version"))?,
        channel: text("channel")?.to_owned(),
        platform: text("platform")?.to_owned(),
        size: row.get("size").and_then(Value::as_u64)?,
        sha256,
    })
}
