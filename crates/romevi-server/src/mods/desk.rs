// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the owner does with the server's mods: enter one, look for newer versions, take another
//! version, go back. Every way ends in the same checks, and when one fails, what was there stays.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use romevi_mods::blocked::{Asked, Blocked, vice_mods_off};
use romevi_mods::judge::{MAX_PACKAGE, MAX_UNPACKED, judge};
use romevi_mods::listing::Deliver;
use romevi_mods::{is_sha256, sha256};

use super::lock::{Lock, Pinned};
use super::places::{Found, find};
use super::set::{Mod, Set, is_program, prepare};
use super::settings::{self, SERVER, Wanted};
use super::source::Source;
use super::store::Store;
use super::web::Web;

/// The mods of the server in one folder.
pub(crate) struct Desk<'a> {
    pub folder: &'a Path,
    pub web: &'a dyn Web,
    pub blocked: Option<&'a Blocked>,
}

/// What came of looking at every mod: the set, and what the owner should know.
#[derive(Debug, Default)]
pub(crate) struct Prepared {
    pub set: Set,
    pub notes: Vec<String>,
}

impl Desk<'_> {
    fn store(&self) -> Store {
        Store::of(self.folder)
    }

    /// Every mod of `mods.toml`, ready to be handed out. A mod that is new is fetched in its
    /// newest version and stays there; one whose file is missing is fetched again. One mod that
    /// cannot be used stops all of them: a server never runs with half its mods.
    pub(crate) fn prepare(&self) -> anyhow::Result<Prepared> {
        let wanted = settings::read(self.folder)?;
        let mut lock = Lock::read(self.folder)?;
        let was = lock.clone();
        lock.mods
            .retain(|id, _| wanted.iter().any(|one| one.id == *id));
        let mut notes = Vec::new();
        let mut mods = Vec::with_capacity(wanted.len());
        for one in &wanted {
            let ready = self.one(one, &mut lock, &mut notes);
            mods.push(ready.with_context(|| format!("mod {}", one.id))?);
        }
        let set = Set::of(mods, &wanted)?;
        if lock != was {
            lock.write(self.folder)?;
        }
        Ok(Prepared { set, notes })
    }

    /// One mod: as the lock file has it, or in the version `mods.toml` names.
    fn one(
        &self,
        wanted: &Wanted,
        lock: &mut Lock,
        notes: &mut Vec<String>,
    ) -> anyhow::Result<Mod> {
        let kept = lock.mods.get(&wanted.id).map(|kept| kept.now.clone());
        let kept = kept.filter(|kept| kept.source == wanted.source.to_string());
        let right = kept.as_ref().is_some_and(|kept| {
            wanted
                .version
                .as_ref()
                .is_none_or(|version| *version == kept.version)
                && wanted
                    .sha256
                    .as_ref()
                    .is_none_or(|hash| *hash == kept.sha256)
                && wanted.source != Source::Own
        });
        if let Some(kept) = kept.as_ref().filter(|_| right) {
            let kept = self.fetched_again(wanted, kept)?;
            lock.set(&wanted.id, kept.clone());
            return self.ready(wanted, &kept);
        }
        let other = self.taken(wanted, wanted.version.as_deref(), kept.as_ref());
        let other = other.and_then(|pinned| Ok((self.ready(wanted, &pinned)?, pinned)));
        match (other, kept) {
            (Ok((ready, pinned)), _) => {
                lock.set(&wanted.id, pinned);
                Ok(ready)
            }
            // The server's own file is in its owner's hands: they hear it at once.
            (Err(why), Some(kept)) if wanted.source != Source::Own => {
                notes.push(format!(
                    "{} stays at version {}: {why:#}",
                    wanted.id, kept.version
                ));
                let kept = self.fetched_again(wanted, &kept)?;
                self.ready(wanted, &kept)
            }
            (Err(why), _) => Err(why),
        }
    }

    /// `pinned` with its file on this server, fetched again when it is gone.
    fn fetched_again(&self, wanted: &Wanted, pinned: &Pinned) -> anyhow::Result<Pinned> {
        if !pinned.seen || self.store().package(&pinned.sha256).is_some() {
            return Ok(pinned.clone());
        }
        let bytes = self.bytes(wanted, &pinned.url)?;
        let bytes = bytes.context("its file is gone, and there is no place to fetch it from")?;
        if sha256(&bytes) != pinned.sha256 {
            bail!("what lies at its address now is another file than the one chosen");
        }
        self.store().keep(&pinned.sha256, &bytes)?;
        Ok(pinned.clone())
    }

    /// A pinned mod checked and ready, unless it is blocked or nobody can fetch it.
    fn ready(&self, wanted: &Wanted, pinned: &Pinned) -> anyhow::Result<Mod> {
        let ready = prepare(wanted, pinned, &self.store())?;
        if let Some(why) = self.blocked.and_then(|list| blocks(list, &ready)) {
            bail!("ROME VI blocked it: {why}");
        }
        let row = &ready.row;
        let alone = row.deliver == Deliver::Source && row.second.is_none();
        if row.vicemods.is_some() && alone && self.off(&wanted.source).is_some() {
            bail!(
                "players cannot fetch it: {}. Name another place in second, or let this server hand it out (path, and a licence or rights that allow it)",
                vice_mods_off()
            );
        }
        Ok(ready)
    }

    /// Why nothing new comes from `source` now.
    fn off(&self, source: &Source) -> Option<String> {
        match self.blocked {
            Some(list) => list.off(source.site()),
            None => matches!(source, Source::ViceMods(_)).then(vice_mods_off),
        }
    }

    /// `version` of the mod `wanted`, or its newest, fetched and checked; `kept` is the one it
    /// takes the place of.
    pub(crate) fn taken(
        &self,
        wanted: &Wanted,
        version: Option<&str>,
        kept: Option<&Pinned>,
    ) -> anyhow::Result<Pinned> {
        let vice = matches!(wanted.source, Source::ViceMods(_));
        if let Some(why) = self.off(&wanted.source).filter(|_| !vice) {
            bail!("nothing new comes from there now: {why}");
        }
        let mut found = if wanted.source == Source::Own {
            own(wanted)
        } else {
            find(self.web, &wanted.source, version, wanted.file.as_deref())?
        };
        if let Some(size) = found.size.filter(|size| *size > MAX_PACKAGE) {
            bail!("its file has {size} bytes; a mod has at most {MAX_PACKAGE}");
        }
        let bytes = self.bytes(wanted, &found.url)?;
        let told = found.sha256.take().filter(|hash| is_sha256(hash));
        let hash = bytes.as_deref().map(sha256).or_else(|| told.clone());
        let hash = hash.context("nobody tells its SHA-256: write it in sha256")?;
        for expected in [&told, &wanted.sha256].into_iter().flatten() {
            if *expected != hash {
                bail!("its file has the SHA-256 {hash}, not {expected}");
            }
        }
        let mut pinned = Pinned::of(wanted.source.to_string(), found, hash);
        if let Some(bytes) = bytes {
            let judged = judge(&pinned.file, &bytes, MAX_UNPACKED);
            pinned.program = is_program(&judged.verdict)?;
            pinned.seen = true;
            pinned.size = bytes.len() as u64;
            pinned.blake3 = romevi_session::resource::hash(&bytes);
            self.store().keep(&pinned.sha256, &bytes)?;
        }
        if let Some(kept) = kept.filter(|_| wanted.source != Source::Own) {
            follows(kept, &pinned, version.is_some())?;
        }
        Ok(pinned)
    }

    /// The file's bytes: the owner's copy, else from `address`, else from the second place. None
    /// when there is no place the server itself can read (Vice Mods).
    fn bytes(&self, wanted: &Wanted, address: &str) -> anyhow::Result<Option<Vec<u8>>> {
        if let Some(path) = &wanted.path {
            return own_file(self.folder, path).map(Some);
        }
        let second = wanted.second.as_deref().filter(|second| *second != SERVER);
        let places = [Some(address).filter(|address| !address.is_empty()), second];
        let mut failed = None;
        for place in places.into_iter().flatten() {
            let checked = super::web::file_address(place);
            match checked.and_then(|()| self.web.read(place, MAX_PACKAGE)) {
                Ok(bytes) => return Ok(Some(bytes)),
                Err(why) => failed = failed.or(Some(why)),
            }
        }
        failed.map_or(Ok(None), Err)
    }

    /// The newest version of each mod that is not the one it has, by id. A place that does not
    /// answer is left out.
    pub(crate) fn newer(&self) -> anyhow::Result<Vec<(String, String)>> {
        let lock = Lock::read(self.folder)?;
        let mut newer = Vec::new();
        for wanted in settings::read(self.folder)? {
            let Some(kept) = lock.mods.get(&wanted.id) else {
                continue;
            };
            if wanted.source == Source::Own {
                continue;
            }
            let found = find(self.web, &wanted.source, None, wanted.file.as_deref());
            if let Ok(found) = found
                && higher(&found.version, &kept.now.version)
            {
                newer.push((wanted.id, found.version));
            }
        }
        Ok(newer)
    }

    /// Mod `id`, or every mod without one, takes `version` or its newest: what changed, in words.
    /// The lock file has it from now on; the running server keeps its set until it is applied.
    pub(crate) fn update(
        &self,
        id: Option<&str>,
        version: Option<&str>,
    ) -> anyhow::Result<Vec<String>> {
        let wanted = settings::read(self.folder)?;
        let mut lock = Lock::read(self.folder)?;
        let meant: Vec<&Wanted> = wanted
            .iter()
            .filter(|one| id.is_none_or(|id| one.id == id))
            .collect();
        if meant.is_empty() {
            bail!("there is no such mod in {}", settings::FILE);
        }
        let mut said = Vec::new();
        for one in meant {
            let outcome = self.update_one(one, version, &mut lock);
            said.push(outcome.unwrap_or_else(|why| format!("{} stays as it is: {why:#}", one.id)));
        }
        lock.write(self.folder)?;
        Ok(said)
    }

    fn update_one(
        &self,
        wanted: &Wanted,
        version: Option<&str>,
        lock: &mut Lock,
    ) -> anyhow::Result<String> {
        let id = &wanted.id;
        if let Some(fixed) = &wanted.version {
            bail!("{} names version {fixed}: change it there", settings::FILE);
        }
        if wanted.source == Source::Own {
            bail!("it is this server's own file: put the new one in its place");
        }
        let kept = lock.mods.get(id).map(|kept| kept.now.clone());
        let kept = kept.filter(|kept| kept.source == wanted.source.to_string());
        let pinned = self.taken(wanted, version, kept.as_ref())?;
        self.ready(wanted, &pinned)?;
        let was = kept.as_ref().map_or("none", |kept| kept.version.as_str());
        if kept
            .as_ref()
            .is_some_and(|kept| kept.sha256 == pinned.sha256)
        {
            return Ok(format!("{id} has version {was} already"));
        }
        let mut said = format!("{id}: version {} instead of {was}", pinned.version);
        if pinned.program {
            said.push_str("; it is a program, so every player is asked again");
        }
        lock.set(id, pinned);
        Ok(said)
    }

    /// Mod `id` takes the version it had before.
    pub(crate) fn back(&self, id: &str) -> anyhow::Result<String> {
        let wanted = settings::read(self.folder)?;
        let wanted = wanted.iter().find(|one| one.id == id);
        let wanted = wanted.with_context(|| format!("there is no mod {id}"))?;
        if let Some(fixed) = &wanted.version {
            bail!("{} names version {fixed}: change it there", settings::FILE);
        }
        let mut lock = Lock::read(self.folder)?;
        let before = lock.swap(id)?.clone();
        let before = self.fetched_again(wanted, &before)?;
        self.ready(wanted, &before)?;
        lock.write(self.folder)?;
        Ok(format!("{id}: back to version {}", before.version))
    }

    /// Delete the files of versions neither the lock file nor `running` names.
    pub(crate) fn tidy(&self, running: &Set) {
        let Ok(lock) = Lock::read(self.folder) else {
            return;
        };
        let kept = lock.mods.values().flat_map(|kept| {
            let before = kept.before.iter().map(|one| one.sha256.clone());
            before.chain([kept.now.sha256.clone()])
        });
        let running = running.mods.iter().map(|one| one.row.sha256.clone());
        self.store().tidy(&kept.chain(running).collect::<Vec<_>>());
    }
}

/// Why `list` blocks the mod, if it does.
pub(crate) fn blocks(list: &Blocked, one: &Mod) -> Option<String> {
    let second = one.row.second.as_deref().unwrap_or_default();
    list.why(&Asked {
        hashes: &one.hashes,
        source: &one.row.source,
        creator: &one.row.creator,
        addresses: &[&one.row.page, &one.row.url, second],
    })
}

/// The server's own file as a source tells of one.
fn own(wanted: &Wanted) -> Found {
    let path = wanted.path.as_deref().unwrap_or_default();
    Found {
        version: wanted.version.clone().unwrap_or_else(|| "1".to_owned()),
        file: path.rsplit('/').next().unwrap_or(path).to_owned(),
        name: wanted.id.clone(),
        ..Found::default()
    }
}

/// The bytes of the owner's copy at `path` below the server's folder.
fn own_file(folder: &Path, path: &str) -> anyhow::Result<Vec<u8>> {
    let unread = || format!("reading {path}");
    let folder: PathBuf = folder.canonicalize().with_context(unread)?;
    let file = folder.join(path).canonicalize().with_context(unread)?;
    if !file.starts_with(&folder) {
        bail!("{path} is not in the server's folder");
    }
    if std::fs::metadata(&file).with_context(unread)?.len() > MAX_PACKAGE {
        bail!("{path} is larger than a mod may be");
    }
    std::fs::read(&file).with_context(unread)
}

/// Whether `new` may take the place of `kept`: the same creator, and no older version unless the
/// owner `named` it.
fn follows(kept: &Pinned, new: &Pinned, named: bool) -> anyhow::Result<()> {
    if !kept.creator.eq_ignore_ascii_case(&new.creator) {
        bail!(
            "it is by {} now, not by {}: if that is right, remove the mod and add it again",
            new.creator,
            kept.creator
        );
    }
    if !named && higher(&kept.version, &new.version) {
        bail!(
            "the newest version there is {}, lower than {}: name it if you want it",
            new.version,
            kept.version
        );
    }
    if kept.version == new.version && kept.sha256 != new.sha256 && !named {
        bail!("version {} has another file than before", new.version);
    }
    Ok(())
}

/// Whether version `one` is higher than `other`, number by number; a version with a word after a
/// `-` (`1.2.0-beta`) comes before the one without.
pub(crate) fn higher(one: &str, other: &str) -> bool {
    let parts = |text: &str| -> Vec<(u64, String)> {
        text.split(['.', '-', '_'])
            .map(|part| match part.parse() {
                Ok(number) => (number, String::new()),
                Err(_) => (0, part.to_lowercase()),
            })
            .collect()
    };
    let compared = |version: &str| {
        let version = version.split('+').next().unwrap_or(version);
        let (core, before) = version.split_once('-').unwrap_or((version, ""));
        (parts(core), before.is_empty(), parts(before))
    };
    compared(one) > compared(other)
}
