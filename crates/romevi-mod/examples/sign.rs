// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Signs a mod package made on this PC, for a `romevi.dll` built to take only that key
//! (romevi-client-artifacts `scripts/package-local.ps1 -Mod`). Releases are signed by the portal.
//!
//! ```text
//! sign key <key file>                        makes a key when there is none; prints its public half
//! sign manifest <key file> <folder> <version> writes the folder's manifest.jws
//! ```

use std::error::Error;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};

const MANIFEST: &str = "manifest.jws";
/// Bytes of a public key's SHA-256 that make its id.
const KEY_ID_BYTES: usize = 8;
const KEY_BYTES: usize = 32;

fn read_key(path: &Path) -> Result<SigningKey, Box<dyn Error>> {
    let mut key = [0u8; KEY_BYTES];
    hex::decode_to_slice(std::fs::read_to_string(path)?.trim(), &mut key)?;
    Ok(SigningKey::from_bytes(&key))
}

fn make_key(path: &Path) -> Result<(), Box<dyn Error>> {
    if !path.exists() {
        let mut key = [0u8; KEY_BYTES];
        getrandom::fill(&mut key).map_err(|error| error.to_string())?;
        std::fs::write(path, hex::encode(key))?;
    }
    println!(
        "{}",
        URL_SAFE_NO_PAD.encode(read_key(path)?.verifying_key().as_bytes())
    );
    Ok(())
}

/// Every file under `folder` but the manifest, with `/` between its parts.
fn files(folder: &Path) -> Result<Vec<(String, PathBuf)>, Box<dyn Error>> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(at) = folders.pop() {
        for entry in std::fs::read_dir(at)? {
            let path = entry?.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let name = path
                .strip_prefix(folder)?
                .to_str()
                .ok_or("a file's name is not text")?
                .replace('\\', "/");
            if name != MANIFEST {
                found.push((name, path));
            }
        }
    }
    found.sort();
    Ok(found)
}

fn sign(key: &Path, folder: &Path, version: &str) -> Result<(), Box<dyn Error>> {
    let key = read_key(key)?;
    let mut listed = Vec::new();
    for (path, at) in files(folder)? {
        let sha256 = hex::encode(Sha256::digest(std::fs::read(at)?));
        listed.push(serde_json::json!({ "path": path, "sha256": sha256 }));
    }
    let count = listed.len();
    let id = hex::encode(&Sha256::digest(key.verifying_key().as_bytes())[..KEY_ID_BYTES]);
    let header =
        serde_json::json!({ "alg": "EdDSA", "typ": "romevi-release-manifest+jws", "kid": id });
    let payload = serde_json::json!({ "format": 1, "product": "mod", "channel": "local",
        "platform": "windows", "version": version, "files": listed });
    let input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header.to_string()),
        URL_SAFE_NO_PAD.encode(payload.to_string())
    );
    let signature = URL_SAFE_NO_PAD.encode(key.sign(input.as_bytes()).to_bytes());
    std::fs::write(folder.join(MANIFEST), format!("{input}.{signature}"))?;
    println!("{count} files signed");
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words[..] {
        ["key", key] => make_key(Path::new(key)),
        ["manifest", key, folder, version] => sign(Path::new(key), Path::new(folder), version),
        _ => Err("sign key <key file> | sign manifest <key file> <folder> <version>".into()),
    }
}
