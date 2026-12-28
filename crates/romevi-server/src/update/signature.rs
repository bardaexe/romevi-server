// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's signature on a build: each release has a manifest that says what it is and the
//! size and SHA-256 of its package, signed with ROME VI's release key (a compact JWS, RFC 7515,
//! `alg` EdDSA). Only a package that a manifest signed with one of [`RELEASE_KEYS`] names is
//! installed, so whoever changed the list or the storage alone could not reach a server.
use anyhow::{Context, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::release::{PRODUCT, Release};

/// The keys a release may be signed with, public halves only, each the `x` of the portal's
/// `/api/v1/downloads/keys`: the same as the launcher's. A new key joins the list, and that
/// server is published, before the portal signs with it.
pub(crate) const RELEASE_KEYS: &[&str] = &["JN8AqBaXHiR_CPeZnBYaC2bX3rnZYTe5GblD6pqcIfk"];

const MANIFEST_TYPE: &str = "romevi-release-manifest+jws";
const MANIFEST_FORMAT: u64 = 1;
/// How many bytes of a public key's SHA-256 make its id, as the portal makes it.
const KEY_ID_BYTES: usize = 8;

/// Checks that `manifest` is signed with one of `keys` and names exactly `release`.
pub(crate) fn check(manifest: &str, release: &Release, keys: &[String]) -> anyhow::Result<()> {
    let payload = signed(manifest, MANIFEST_TYPE, keys).context("the build's signature")?;
    let text = |path: &str| payload.pointer(path).and_then(Value::as_str);
    let same = payload.get("format").and_then(Value::as_u64) == Some(MANIFEST_FORMAT)
        && text("/product") == Some(PRODUCT)
        && text("/channel") == Some(&release.channel)
        && text("/platform") == Some(&release.platform)
        && text("/version") == Some(&release.build.to_string())
        && text("/package/sha256").is_some_and(|sha| sha.eq_ignore_ascii_case(&release.sha256))
        && payload.pointer("/package/size").and_then(Value::as_u64) == Some(release.size);
    if !same {
        bail!("the build is not the one its signature is for");
    }
    Ok(())
}

/// What the signed text `manifest` of the type `kind` says, once its signature is checked.
pub(crate) fn signed(manifest: &str, kind: &str, keys: &[String]) -> anyhow::Result<Value> {
    let decode = |text: &str| {
        URL_SAFE_NO_PAD
            .decode(text)
            .context("not a signed manifest")
    };
    let (input, signature) = manifest
        .trim()
        .rsplit_once('.')
        .context("not a signed manifest")?;
    let (header, payload) = input.split_once('.').context("not a signed manifest")?;
    let header: Value = serde_json::from_slice(&decode(header)?)?;
    let said = |key: &str| header.get(key).and_then(Value::as_str);
    if said("alg") != Some("EdDSA") || said("typ") != Some(kind) {
        bail!("not a signed manifest");
    }
    let key = keys
        .iter()
        .filter_map(|key| URL_SAFE_NO_PAD.decode(key).ok())
        .find(|key| said("kid") == Some(&key_id(key)))
        .context("signed with a key this server does not know")?;
    let key = VerifyingKey::from_bytes(key.as_slice().try_into().context("a key of ours")?)?;
    let signature = Signature::from_slice(&decode(signature)?)?;
    key.verify_strict(input.as_bytes(), &signature)
        .context("not signed by ROME VI")?;
    Ok(serde_json::from_slice(&decode(payload)?)?)
}

/// The id of a public key.
pub(crate) fn key_id(key: &[u8]) -> String {
    Sha256::digest(key)[..KEY_ID_BYTES]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
