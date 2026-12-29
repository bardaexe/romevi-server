// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the portal offers this DLL: `GET /api/v1/downloads/mod` answers with the newest version's
//! signed manifest and a link to its package. Only the manifest is believed; the link is where bytes
//! come from that have to match it.

use std::io::Read;
use std::path::Path;

use serde::Deserialize;

use crate::manifest::{self, Release};
use crate::package::{IN_GAME, inside};
use crate::versions::Version;

/// The channel followed here. Others need an account, which ROME VI's own program has.
const CHANNEL: &str = "release";
/// The package's file name on the portal, as the launcher expects it.
const FILE: &str = "romevi-mod-windows.zip";
/// The largest package taken, whatever the manifest says.
const PACKAGE_MAX: u64 = 4 * 1024 * 1024 * 1024;
/// The characters of a SHA-256 in hex.
const SHA256_HEX: usize = 64;

/// Why nothing was installed. The words are for `mod.log`; the player's are in `words.rs`.
#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum Why {
    #[error("the portal cannot be reached ({0})")]
    Offline(String),
    #[error("the portal answered with an error (HTTP {0})")]
    Refused(u32),
    #[error("the portal's answer could not be read")]
    Answer,
    #[error("the portal's link leads somewhere ROME VI is not downloaded from")]
    Elsewhere,
    #[error("the connection was lost during the download")]
    Lost,
    #[error("the download is not one ROME VI signed: {0}")]
    NotSigned(&'static str),
    #[error("there is not enough room on the disk")]
    DiskFull,
    #[error("the files could not be written ({0})")]
    Disk(String),
}

impl Why {
    /// Whether trying again in a moment may help.
    pub fn may_pass(&self) -> bool {
        matches!(self, Self::Offline(_) | Self::Lost)
    }
}

impl From<std::io::Error> for Why {
    fn from(error: std::io::Error) -> Self {
        use std::io::ErrorKind::{QuotaExceeded, StorageFull};
        match error.kind() {
            StorageFull | QuotaExceeded => Self::DiskFull,
            _ => Self::Disk(error.to_string()),
        }
    }
}

/// Where versions come from: the portal (`http.rs`); tests bring their own.
pub trait Source {
    /// The portal's answer; none when it offers no version.
    fn newest(&self) -> Result<Option<Vec<u8>>, Why>;
    /// The package at `url`, from its byte `from` on. A place that cannot begin there begins at 0: the
    /// answer says where it does.
    fn package(&self, url: &str, from: u64) -> Result<(u64, Box<dyn Read + '_>), Why>;
}

#[derive(Deserialize)]
struct Answer {
    manifest: String,
    url: String,
}

/// A version the portal offers, its manifest checked.
#[derive(Debug)]
pub struct Offer {
    pub release: Release,
    pub version: Version,
    /// The manifest as signed, kept beside the files.
    pub text: String,
    pub url: String,
}

/// The offer in the portal's answer, when its manifest is signed with one of `keys` and is of a whole
/// version for everyone.
pub fn offer(answer: &[u8], keys: &[&str]) -> Result<Offer, Why> {
    let answer: Answer = serde_json::from_slice(answer).map_err(|_| Why::Answer)?;
    let release = manifest::read(&answer.manifest, keys).map_err(|error| {
        Why::NotSigned(match error {
            manifest::Error::UnknownKey => "its key is not known to this romevi.dll",
            manifest::Error::Another => "its manifest is of something else",
            _ => "its signature is wrong",
        })
    })?;
    let version = Version::parse(&release.version).filter(|_| whole(&release));
    Ok(Offer {
        version: version.ok_or(Why::NotSigned("its manifest is not of a whole version"))?,
        text: answer.manifest,
        url: answer.url,
        release,
    })
}

fn whole(release: &Release) -> bool {
    let package = &release.package;
    let listed = |name: &&str| release.files.iter().any(|file| file.path == *name);
    release.channel == CHANNEL
        && package.name == FILE
        && (1..=PACKAGE_MAX).contains(&package.size)
        && package.sha256.len() == SHA256_HEX
        && IN_GAME.iter().all(listed)
        && (release.files.iter()).all(|file| inside(Path::new(""), &file.path).is_some())
}
