// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Making the files the game loads from placed `.dds` files: each texture checked again, laid
//! out for the console and put in a store file of its own run (`<mount>\stores\<16 hex>.ttpf`),
//! and the alias tables that bind names to the textures (`<16 hex>.tdup`). Files are written
//! under a temporary name and renamed, and a store already on disk with the right length is
//! kept (a second run reuses it).

use romevi_game::texture_store::class::{Class, Family as ClassFamily, Shape};
use romevi_game::texture_store::{edup, etpf};
use romevi_session::assets::dds::{self, Dds, Family};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The folder under the mount the files are written in.
pub const STORES: &str = "stores";
/// Raised when the bytes written for the same textures change, so old files are not reused.
const BUILDER_VERSION: &str = "romevi-texture-store-1";
/// Hex digits of a file's name.
const NAME_DIGITS: usize = 16;
/// The prefix of a content key's name: `model_key("romevi:" + BLAKE3 hex)`.
const CONTENT_PREFIX: &str = "romevi:";
/// The extension of a temporary file before its rename.
const PARTIAL: &str = "part";

/// The key of a texture's content in our stores.
pub fn content_key(hash: &str) -> u64 {
    romevi_natives::model_key(&format!("{CONTENT_PREFIX}{hash}"))
}

/// A texture to put in a store: its content hash and where its file is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub hash: String,
    pub host: PathBuf,
}

/// The game's class family of a texture's family.
pub fn class_family(family: Family) -> ClassFamily {
    match family {
        Family::Small => ClassFamily::Small,
        Family::Pair => ClassFamily::Pair,
        Family::Single => ClassFamily::Single,
        Family::Chain => ClassFamily::Chain,
    }
}

/// The class of a checked texture.
pub fn class_of(texture: &Dds) -> Result<Class, String> {
    let shape = Shape {
        width: texture.width,
        height: texture.height,
        format: texture.format.dxgi,
        element_bytes: texture.format.element_bytes,
        block: texture.format.block,
        levels: texture.levels,
        family: class_family(texture.family),
    };
    Class::new(&shape).map_err(|why| why.to_string())
}

/// The texture of a `.dds` file's bytes laid out for the console: its class and its bytes.
pub fn tiled(bytes: &[u8]) -> Result<(u64, Vec<u8>), String> {
    let texture = dds::check(bytes).map_err(|why| why.to_string())?;
    let class = class_of(&texture)?;
    let layout = &class.layout;
    let mut out = vec![0u8; layout.size as usize];
    let mut at = texture.data;
    for level in 0..texture.levels {
        let size = dds::level_bytes(texture.width, texture.height, texture.format, level) as usize;
        let linear = bytes
            .get(at..at + size)
            .ok_or("the file ends inside its levels")?;
        let elements = (texture.width >> level)
            .max(1)
            .div_ceil(texture.format.block);
        let row_pitch = (elements * texture.format.element_bytes) as usize;
        layout
            .tile(&mut out, level, linear, row_pitch)
            .map_err(|why| format!("the console layout refused level {level}: {why:?}"))?;
        at += size;
    }
    Ok((class.key, out))
}

/// The name of a file of these contents: hex digits of their BLAKE3 and the builder's version.
fn name_of(parts: &[&[u8]]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(BUILDER_VERSION.as_bytes());
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().to_hex()[..NAME_DIGITS].to_owned()
}

/// Write `bytes` to `path` through a temporary file, unless a file of that length is there.
fn write_once(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::metadata(path).is_ok_and(|meta| meta.len() == bytes.len() as u64) {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let partial = path.with_extension(PARTIAL);
    fs::write(&partial, bytes)?;
    fs::rename(&partial, path)
}

/// A store written: its file name (no folder) and the content keys it holds, sorted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub file: String,
    pub keys: Vec<u64>,
}

/// Write one store of `sources` in `folder`. A source that does not read or check is left out
/// with a line in the log; none left is no store.
pub fn store(folder: &Path, sources: &[Source]) -> io::Result<Option<Written>> {
    let mut hashes: Vec<&str> = sources.iter().map(|source| source.hash.as_str()).collect();
    hashes.sort_unstable();
    hashes.dedup();
    let mut textures = Vec::new();
    for hash in hashes {
        let Some(source) = sources.iter().find(|source| source.hash == hash) else {
            continue;
        };
        let made = fs::read(&source.host)
            .map_err(|error| error.to_string())
            .and_then(|bytes| tiled(&bytes));
        match made {
            Ok((class, bytes)) => textures.push((content_key(hash), class, bytes, hash)),
            Err(why) => tracing::warn!("textures: {} left out: {why}", source.host.display()),
        }
    }
    if textures.is_empty() {
        return Ok(None);
    }
    let entries: Vec<etpf::Texture<'_>> = textures
        .iter()
        .map(|(key, class, bytes, _)| etpf::Texture {
            key: *key,
            class: *class,
            bytes,
        })
        .collect();
    let bytes = etpf::write(&entries).map_err(io::Error::other)?;
    let names: Vec<&[u8]> = textures.iter().map(|(.., hash)| hash.as_bytes()).collect();
    let file = format!("{}.ttpf", name_of(&names));
    write_once(&folder.join(&file), &bytes)?;
    let mut keys: Vec<u64> = textures.iter().map(|(key, ..)| *key).collect();
    keys.sort_unstable();
    Ok(Some(Written { file, keys }))
}

/// Write the alias table of `pairs` in `folder`: its file name.
pub fn alias_table(folder: &Path, pairs: &[(u64, u64)]) -> io::Result<String> {
    let bytes = edup::write(pairs).map_err(io::Error::other)?;
    let file = format!("{}.tdup", name_of(&[&bytes]));
    write_once(&folder.join(&file), &bytes)?;
    Ok(file)
}

#[cfg(test)]
#[path = "build_tests.rs"]
mod tests;
