// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The mods a server runs with, all checked: what launchers are told, what the server hands out.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, bail};
use romevi_mods::entries;
use romevi_mods::judge::{self, Judged, MAX_UNPACKED, Verdict};
use romevi_mods::listing::{Deliver, MAX_NAME, MAX_PROGRAMS, MAX_VERSION, Row, clean, mark};
use romevi_mods::manifest::Manifest;
use romevi_session::assets::limits::{MAX_ASSET_FILES, MAX_ASSET_TOTAL};

use super::license::passes_on;
use super::lock::Pinned;
use super::settings::{SERVER, Wanted};
use super::source::Source;
use super::store::{GameFile, Store};
use super::web::file_address;

/// One mod, ready.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mod {
    pub row: Row,
    /// The game's files of it; none of a program.
    pub files: Vec<GameFile>,
    /// The package, when the server hands it out itself.
    pub package: Option<PathBuf>,
    /// The hashes the block list is asked for: the package's and those of what is in it.
    pub hashes: Vec<String>,
    /// What its manifest calls itself, and the mods that needs.
    names: Vec<String>,
    needs: Vec<String>,
}

/// All of them, in the order they load.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Set {
    pub mods: Vec<Mod>,
    pub mark: String,
}

impl Set {
    pub(crate) fn rows(&self) -> Vec<Row> {
        self.mods.iter().map(|one| one.row.clone()).collect()
    }

    pub(crate) fn programs(&self) -> usize {
        self.mods.iter().filter(|one| one.row.program).count()
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.mods.iter().map(|one| one.row.size).sum()
    }

    /// Whether a player needs a launcher that knows server mods: only files the server itself
    /// hands out reach older ones too.
    pub(crate) fn needs_launcher(&self) -> bool {
        let old = |one: &Mod| !one.row.program && one.row.deliver == Deliver::Server;
        !self.mods.iter().all(old)
    }

    /// The mod's name with `sha256`.
    pub(crate) fn named(&self, sha256: &str) -> Option<&str> {
        let one = self.mods.iter().find(|one| one.row.sha256 == sha256);
        one.map(|one| one.row.name.as_str())
    }

    /// `mods` together, or why they do not go together.
    pub(crate) fn of(mods: Vec<Mod>, wanted: &[Wanted]) -> anyhow::Result<Self> {
        let programs = mods.iter().filter(|one| one.row.program).count();
        if programs > MAX_PROGRAMS {
            bail!("{programs} of the mods are programs; a server has at most {MAX_PROGRAMS}");
        }
        let files = || mods.iter().flat_map(|one| &one.files);
        let weight: u64 = files().map(|file| file.size).sum();
        if files().count() > MAX_ASSET_FILES || weight > MAX_ASSET_TOTAL {
            bail!("the mods together hold more files than a server may stream");
        }
        agree(&mods, wanted)?;
        let rows: Vec<Row> = mods.iter().map(|one| one.row.clone()).collect();
        Ok(Self {
            mark: mark(&rows),
            mods,
        })
    }
}

/// No two of `mods` change the same file of the game, and each has the mods it needs.
fn agree(mods: &[Mod], wanted: &[Wanted]) -> anyhow::Result<()> {
    let mut claimed: BTreeMap<String, &Mod> = BTreeMap::new();
    for one in mods {
        for file in &one.files {
            let name = file.leaf.to_lowercase();
            let same = |other: &&Mod| {
                other
                    .files
                    .iter()
                    .any(|theirs| theirs.blake3 == file.blake3)
            };
            if let Some(other) = claimed.insert(name, one).filter(|other| !same(other)) {
                bail!(
                    "{} and {} both change {}: take one of them out",
                    other.row.id,
                    one.row.id,
                    file.leaf
                );
            }
        }
        let without = wanted.iter().find(|wanted| wanted.id == one.row.id);
        let without = without
            .map(|wanted| wanted.without.as_slice())
            .unwrap_or_default();
        for need in &one.needs {
            let there = mods.iter().any(|other| other.names.contains(need));
            if !there && !without.iter().any(|name| plain(name) == *need) {
                bail!(
                    "{} needs the mod {need}, which is not in mods.toml: add it, or write without = [\"{need}\"] if it does without",
                    one.row.id
                );
            }
        }
    }
    Ok(())
}

/// A mod's name as needs are compared: the part after its creator, in small letters.
fn plain(name: &str) -> String {
    name.rsplit(['/', ':'])
        .next()
        .unwrap_or(name)
        .trim()
        .to_lowercase()
}

/// The owner's word for it, else what was found, as plain text.
fn shown(owner: Option<&String>, found: &str, most: usize) -> String {
    clean(owner.map_or(found, String::as_str), most)
}

/// The mod `wanted` as `pinned` has it, its package judged anew from the store.
pub(crate) fn prepare(wanted: &Wanted, pinned: &Pinned, store: &Store) -> anyhow::Result<Mod> {
    let package = if pinned.seen {
        let bytes = store.package(&pinned.sha256);
        Some(bytes.context("its file is missing on the server")?)
    } else {
        None
    };
    let judged = package
        .as_deref()
        .map(|bytes| judge::judge(&pinned.file, bytes, MAX_UNPACKED));
    let program = match judged.as_ref().map(|judged| &judged.verdict) {
        Some(verdict) => is_program(verdict)?,
        None => true,
    };
    let entry = if program {
        libraries(wanted, pinned, judged.as_ref(), package.as_deref())?
    } else {
        Vec::new()
    };
    let deliver = deliver(wanted, pinned)?;
    let manifest = judged
        .as_ref()
        .map(|judged| Manifest::of(&judged.manifests));
    let manifest = manifest.unwrap_or_default();
    let files = match &judged {
        Some(judged) if !program => store.files(&pinned.sha256, &judged.files)?,
        _ => Vec::new(),
    };
    let license = shown(wanted.license.as_ref(), &pinned.license, MAX_VERSION);
    let row = Row {
        id: wanted.id.clone(),
        name: shown(wanted.name.as_ref(), &pinned.name, MAX_NAME),
        version: clean(&pinned.version, MAX_VERSION),
        // Where its source names one, that one counts: the list of blocked creators goes by it.
        creator: match pinned.creator.as_str() {
            "" => shown(wanted.creator.as_ref(), "", MAX_NAME),
            creator => clean(creator, MAX_NAME),
        },
        license,
        source: wanted.source.site().to_owned(),
        page: pinned.page.clone(),
        program,
        sha256: pinned.sha256.clone(),
        blake3: pinned.blake3.clone(),
        size: pinned.size,
        deliver,
        url: match deliver {
            Deliver::Source => pinned.url.clone(),
            Deliver::Server => String::new(),
        },
        vicemods: pinned.vicemods.clone(),
        second: wanted.second.clone(),
        entry,
    };
    let by_server =
        program && (deliver == Deliver::Server || row.second.as_deref() == Some(SERVER));
    Ok(Mod {
        package: by_server.then(|| store.package_path(&pinned.sha256)),
        hashes: hashes(pinned, package.as_deref()),
        names: [&wanted.id, &manifest.id, &pinned.name]
            .map(|name| plain(name))
            .to_vec(),
        needs: manifest.requires.iter().map(|need| plain(need)).collect(),
        files,
        row,
    })
}

/// Whether the package is a program, or why the server cannot use it.
pub(crate) fn is_program(verdict: &Verdict) -> anyhow::Result<bool> {
    match verdict {
        Verdict::Files => Ok(false),
        Verdict::Program(_) => Ok(true),
        Verdict::Unsupported(what) => bail!(
            "ROME VI cannot give these files to the game yet, and half a mod is not used: {what}"
        ),
        Verdict::Refused(why) => bail!("its file is refused: {why}"),
    }
}

/// The files of a program that are loaded. Without a look inside, the owner's word goes on: the
/// game chooses and checks for itself.
fn libraries(
    wanted: &Wanted,
    pinned: &Pinned,
    judged: Option<&Judged>,
    package: Option<&[u8]>,
) -> anyhow::Result<Vec<String>> {
    let (Some(judged), Some(package)) = (judged, package) else {
        return Ok(wanted.entry.clone());
    };
    let chosen = entries::choose(&judged.paths, &wanted.entry)?;
    let unpacked = judge::unpack(&pinned.file, package, MAX_UNPACKED)?;
    for path in &chosen {
        let bytes = unpacked.iter().find(|entry| entry.path == *path);
        if !bytes.is_some_and(|entry| entries::is_library(&entry.bytes)) {
            bail!("{path} is no library for 64-bit Windows");
        }
    }
    Ok(chosen)
}

/// Who hands the mod to players, or why nobody may or can.
fn deliver(wanted: &Wanted, pinned: &Pinned) -> anyhow::Result<Deliver> {
    let license = wanted.license.as_ref().unwrap_or(&pinned.license);
    let free = wanted.rights || passes_on(license);
    let stated = if license.is_empty() {
        "no licence"
    } else {
        license.as_str()
    };
    let by_server = wanted.deliver == Some(Deliver::Server)
        || wanted.second.as_deref() == Some(SERVER)
        || wanted.source == Source::Own;
    if by_server && !free {
        bail!(
            "it has {stated}, which does not let this server hand it on: leave deliver out, or write rights = \"own\" or rights = \"permission\" if you made it or its creator allowed it"
        );
    }
    if by_server && !pinned.seen {
        bail!("this server has no copy of it to hand out: name one in path");
    }
    let deliver = match wanted.deliver {
        Some(deliver) if wanted.source != Source::Own => deliver,
        _ if free && pinned.seen => Deliver::Server,
        _ => Deliver::Source,
    };
    if deliver == Deliver::Source && pinned.vicemods.is_none() {
        file_address(&pinned.url).context("players cannot fetch it")?;
    }
    Ok(deliver)
}

/// The SHA-256 of the package and of every file in it that can be read.
fn hashes(pinned: &Pinned, package: Option<&[u8]>) -> Vec<String> {
    let mut hashes = vec![pinned.sha256.clone()];
    let inside = package.and_then(|bytes| judge::unpack(&pinned.file, bytes, MAX_UNPACKED).ok());
    for entry in inside.unwrap_or_default() {
        hashes.push(romevi_mods::sha256(&entry.bytes));
    }
    hashes.sort();
    hashes.dedup();
    hashes
}
