// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! An installed version's signed manifest, `manifest.jws`: the portal's statement of its files and
//! their SHA-256, a compact JWS (RFC 7515, `alg` EdDSA). It is the form the launcher checks its
//! downloads with (romevi-client `net/release_manifest.rs`), checked here against the same keys.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The keys a release's manifest may be signed with, public halves only, each the `x` of
/// `https://api.romevi.net/api/v1/downloads/keys`: the launcher's `RELEASE_KEYS`. Both are tested
/// against the same list (`tests/next-version.json`).
const RELEASE_KEYS: &[&str] = &["JN8AqBaXHiR_CPeZnBYaC2bX3rnZYTe5GblD6pqcIfk"];
/// The key of a package made on this PC (`examples/sign.rs`), when this DLL was built for one. A
/// released `romevi.dll` has none, and with it no feed but the portal's (`http.rs`).
pub const LOCAL_KEY: Option<&str> = option_env!("ROMEVI_MOD_KEY");

const MANIFEST_TYPE: &str = "romevi-release-manifest+jws";
const MANIFEST_FORMAT: u32 = 1;
const PRODUCT: &str = "mod";
const PLATFORM: &str = "windows";
/// Bytes of a public key's SHA-256 that make its id, as the portal makes it.
const KEY_ID_BYTES: usize = 8;

/// The keys built into this DLL.
pub fn keys() -> Vec<&'static str> {
    RELEASE_KEYS.iter().copied().chain(LOCAL_KEY).collect()
}

/// One file of a version.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct File {
    /// Relative to the version's folder, with `/`.
    pub path: String,
    /// 64 hex digits.
    pub sha256: String,
}

/// The file a version is downloaded as.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Download {
    pub name: String,
    pub size: u64,
    /// 64 hex digits.
    pub sha256: String,
}

/// What a signed manifest of the mod says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub channel: String,
    pub version: String,
    /// Empty in one made on this PC, which names no download.
    pub package: Download,
    pub files: Vec<File>,
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    typ: String,
    kid: String,
}

#[derive(Deserialize)]
struct Payload {
    format: u32,
    product: String,
    #[serde(default)]
    channel: String,
    platform: String,
    version: String,
    #[serde(default)]
    package: Download,
    files: Vec<File>,
}

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("this romevi.dll carries no key to check ROME VI with")]
    NoKey,
    #[error("its manifest is signed with a key this romevi.dll does not know")]
    UnknownKey,
    #[error("its manifest is not signed by ROME VI")]
    Signature,
    #[error("its manifest is of something else")]
    Another,
}

fn decode(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

/// The id of a public key.
fn key_id(key: &[u8]) -> String {
    Sha256::digest(key)[..KEY_ID_BYTES]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn key_with_id(keys: &[&str], id: &str) -> Option<VerifyingKey> {
    keys.iter()
        .filter_map(|key| decode(key))
        .find(|key| key_id(key) == id)
        .and_then(|key| VerifyingKey::from_bytes(key.as_slice().try_into().ok()?).ok())
}

/// What `manifest` says, when it is signed with one of `keys` and is of the mod.
pub fn read(manifest: &str, keys: &[&str]) -> Result<Release, Error> {
    if keys.is_empty() {
        return Err(Error::NoKey);
    }
    let (input, signature) = manifest.trim().rsplit_once('.').ok_or(Error::Signature)?;
    let (header, payload) = input.split_once('.').ok_or(Error::Signature)?;
    let header: Header = decode(header)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or(Error::Signature)?;
    if header.alg != "EdDSA" || header.typ != MANIFEST_TYPE {
        return Err(Error::Signature);
    }
    let key = key_with_id(keys, &header.kid).ok_or(Error::UnknownKey)?;
    let signature = decode(signature)
        .and_then(|bytes| Signature::from_slice(&bytes).ok())
        .ok_or(Error::Signature)?;
    key.verify_strict(input.as_bytes(), &signature)
        .map_err(|_| Error::Signature)?;
    decode(payload)
        .and_then(|bytes| serde_json::from_slice::<Payload>(&bytes).ok())
        .filter(|payload| {
            payload.format == MANIFEST_FORMAT
                && payload.product == PRODUCT
                && payload.platform == PLATFORM
        })
        .map(|payload| Release {
            channel: payload.channel,
            version: payload.version,
            package: payload.package,
            files: payload.files,
        })
        .ok_or(Error::Another)
}

/// As [`read`], and of that `version`.
pub fn open(manifest: &str, keys: &[&str], version: &str) -> Result<Release, Error> {
    let release = read(manifest, keys)?;
    if release.version == version {
        Ok(release)
    } else {
        Err(Error::Another)
    }
}

/// A key made for a test, and what it signs.
#[cfg(test)]
pub mod testing {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    pub struct TestKey(SigningKey);

    impl TestKey {
        pub fn new(seed: u8) -> Self {
            Self(SigningKey::from_bytes(&[seed; 32]))
        }

        pub fn public(&self) -> String {
            URL_SAFE_NO_PAD.encode(self.0.verifying_key().as_bytes())
        }

        pub fn sign(&self, payload: &serde_json::Value) -> String {
            let header = serde_json::json!({ "alg": "EdDSA", "typ": MANIFEST_TYPE,
                "kid": key_id(self.0.verifying_key().as_bytes()) });
            let input = format!(
                "{}.{}",
                URL_SAFE_NO_PAD.encode(header.to_string()),
                URL_SAFE_NO_PAD.encode(payload.to_string())
            );
            let signature = self.0.sign(input.as_bytes());
            format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::TestKey;
    use super::*;
    use serde_json::json;

    fn payload() -> serde_json::Value {
        json!({ "format": 1, "product": "mod", "channel": "release", "platform": "windows",
            "version": "0.2.0", "package": { "name": "mod.zip", "size": 1, "sha256": "00" },
            "files": [{ "path": "framework/romevi-client.dll", "sha256": "ab" }] })
    }

    #[test]
    fn only_a_manifest_of_this_version_signed_with_a_built_in_key_opens() {
        let (key, other) = (TestKey::new(1), TestKey::new(2));
        let public = key.public();
        let signed = key.sign(&payload());
        let files = open(&signed, &[&public], "0.2.0").unwrap().files;
        assert_eq!(files[0].path, "framework/romevi-client.dll");
        assert_eq!(open(&signed, &[], "0.2.0"), Err(Error::NoKey));
        assert_eq!(
            open(&signed, &[&other.public()], "0.2.0"),
            Err(Error::UnknownKey)
        );
        assert_eq!(open(&signed, &[&public], "0.2.1"), Err(Error::Another));
        let mut client = payload();
        client["product"] = json!("client");
        assert_eq!(
            open(&key.sign(&client), &[&public], "0.2.0"),
            Err(Error::Another)
        );
    }

    #[test]
    fn the_release_keys_are_the_launchers() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("../tests/next-version.json")).unwrap();
        assert_eq!(json!(RELEASE_KEYS), table["release_keys"]);
        for key in RELEASE_KEYS {
            let key = decode(key).unwrap();
            VerifyingKey::from_bytes(key.as_slice().try_into().unwrap()).unwrap();
        }
    }

    #[test]
    fn a_changed_manifest_does_not_open() {
        let key = TestKey::new(1);
        let public = key.public();
        let signed = key.sign(&payload());
        let mut changed = payload();
        changed["files"][0]["sha256"] = json!("cd");
        let mut parts: Vec<&str> = signed.split('.').collect();
        let body = URL_SAFE_NO_PAD.encode(changed.to_string());
        parts[1] = &body;
        for text in [
            parts.join("."),
            "a.b".to_owned(),
            String::new(),
            signed[1..].to_owned(),
        ] {
            assert_eq!(open(&text, &[&public], "0.2.0"), Err(Error::Signature));
        }
    }
}
