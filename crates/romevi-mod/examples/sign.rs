// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Signs a mod package made on this PC, for a `romevi.dll` built to take that key too
//! (romevi-client-artifacts `scripts/package-local.ps1 -Mod`). Releases are signed by the portal.
//!
//! ```text
//! sign key <key file>                               makes a key when there is none; prints its public half
//! sign manifest <key file> <folder> <version>       writes the folder's manifest.jws
//! sign package <key file> <folder> <version> <out>  packs the folder as the portal gives a version out,
//!                                                   into <out>, with the portal's answer (`stand_in.rs`)
//! ```

use std::error::Error;
use std::io::Write;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MANIFEST: &str = "manifest.jws";
/// The package and its own list of its files.
const PACKAGE: &str = "romevi-mod-windows.zip";
const LIST: &str = "SHA256SUMS";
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

/// A file of a version: its path with `/`, where it lies, and its SHA-256.
struct Listed {
    path: String,
    at: PathBuf,
    sha256: String,
}

/// Every file under `folder` but the manifest.
fn files(folder: &Path) -> Result<Vec<Listed>, Box<dyn Error>> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(here) = folders.pop() {
        for entry in std::fs::read_dir(here)? {
            let at = entry?.path();
            if at.is_dir() {
                folders.push(at);
                continue;
            }
            let path = at
                .strip_prefix(folder)?
                .to_str()
                .ok_or("a file's name is not text")?
                .replace('\\', "/");
            if path != MANIFEST {
                let sha256 = hex::encode(Sha256::digest(std::fs::read(&at)?));
                found.push(Listed { path, at, sha256 });
            }
        }
    }
    found.sort_by(|one, other| one.path.cmp(&other.path));
    Ok(found)
}

fn signed(key: &SigningKey, mut payload: Value, files: &[Listed]) -> String {
    let id = hex::encode(&Sha256::digest(key.verifying_key().as_bytes())[..KEY_ID_BYTES]);
    let header = json!({ "alg": "EdDSA", "typ": "romevi-release-manifest+jws", "kid": id });
    let listed = files
        .iter()
        .map(|file| json!({ "path": file.path, "sha256": file.sha256 }));
    payload["files"] = listed.collect();
    let input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header.to_string()),
        URL_SAFE_NO_PAD.encode(payload.to_string())
    );
    let signature = URL_SAFE_NO_PAD.encode(key.sign(input.as_bytes()).to_bytes());
    format!("{input}.{signature}")
}

fn sign(key: &Path, folder: &Path, version: &str) -> Result<(), Box<dyn Error>> {
    let files = files(folder)?;
    let payload = json!({ "format": 1, "product": "mod", "channel": "local",
        "platform": "windows", "version": version });
    let text = signed(&read_key(key)?, payload, &files);
    std::fs::write(folder.join(MANIFEST), text)?;
    println!("{} files signed", files.len());
    Ok(())
}

fn pack(key: &Path, folder: &Path, version: &str, out: &Path) -> Result<(), Box<dyn Error>> {
    let files = files(folder)?;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let how = zip::write::SimpleFileOptions::default();
    let mut list = String::new();
    for file in &files {
        zip.start_file(file.path.as_str(), how)?;
        zip.write_all(&std::fs::read(&file.at)?)?;
        list += &format!("{}  {}\n", file.sha256, file.path);
    }
    zip.start_file(LIST, how)?;
    zip.write_all(list.as_bytes())?;
    let package = zip.finish()?.into_inner();
    let payload = json!({ "format": 1, "product": "mod", "channel": "release",
        "platform": "windows", "version": version, "package": { "name": PACKAGE,
            "size": package.len(), "sha256": hex::encode(Sha256::digest(&package)) } });
    let manifest = signed(&read_key(key)?, payload, &files);
    let answer = json!({ "manifest": manifest, "url": format!("/{PACKAGE}") });
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join(PACKAGE), &package)?;
    std::fs::write(out.join("answer.json"), answer.to_string())?;
    println!("{} files in {} bytes", files.len(), package.len());
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words[..] {
        ["key", key] => make_key(Path::new(key)),
        ["manifest", key, folder, version] => sign(Path::new(key), Path::new(folder), version),
        ["package", key, folder, version, out] => {
            pack(Path::new(key), Path::new(folder), version, Path::new(out))
        }
        _ => Err("sign key <key file> | sign manifest <key file> <folder> <version> | sign package <key file> <folder> <version> <out>".into()),
    }
}
