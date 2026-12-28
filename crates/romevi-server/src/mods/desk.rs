// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The mods of `mods.toml` made ready at start: in the version the file names, else the one they
//! have, else the newest. Every way ends in the same checks. When one fails the server does not
//! start: it never runs with other mods than the file says.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use romevi_mods::blocked::{Asked, Blocked, vice_mods_off};
use romevi_mods::judge::{MAX_PACKAGE, MAX_UNPACKED, judge};
use romevi_mods::listing::Deliver;
use romevi_mods::manifest::Manifest;
use romevi_mods::{is_sha256, sha256};

use super::keys::SERVER;
use super::lock::{Lock, Pinned};
use super::places::{Found, find};
use super::set::{Mod, Set, is_program, prepare};
use super::settings::{self, FILE, Wanted};
use super::source::Source;
use super::store::Store;
use super::web::Web;

/// The mods of the server in one folder.
pub(crate) struct Desk<'a> {
    pub folder: &'a Path,
    pub web: &'a dyn Web,
    pub blocked: Option<&'a Blocked>,
}

impl Desk<'_> {
    fn store(&self) -> Store {
        Store::of(self.folder)
    }

    /// Every mod of `mods.toml`, ready to be handed out. One mod that cannot be used stops all of
    /// them: a server never runs with half its mods.
    pub(crate) fn prepare(&self) -> anyhow::Result<Set> {
        let wanted = settings::read(self.folder)?;
        let mut lock = Lock::read(self.folder)?;
        let was = lock.clone();
        lock.mods
            .retain(|id, _| wanted.iter().any(|one| one.id == *id));
        let mut mods = Vec::with_capacity(wanted.len());
        for one in &wanted {
            let ready = self.one(one, &mut lock);
            mods.push(ready.with_context(|| format!("{FILE}:{}: [mod.{}]", one.line, one.id))?);
        }
        let set = Set::of(mods, &wanted).context(FILE)?;
        if lock != was {
            lock.write(self.folder)?;
        }
        Ok(set)
    }

    /// One mod: in the version `mods.toml` names, else in the one it has, else the newest.
    fn one(&self, wanted: &Wanted, lock: &mut Lock) -> anyhow::Result<Mod> {
        let source = wanted.source.to_string();
        let kept = lock.mods.get(&wanted.id);
        let kept = kept.filter(|kept| kept.now.source == source);
        let meant = |one: &&Pinned| {
            let version = wanted.version.as_ref();
            one.source == source
                && one.picked == wanted.file
                && version.is_none_or(|version| *version == one.version)
        };
        let here = match kept {
            // The server's own file is in its owner's hands: it is read anew.
            _ if wanted.source == Source::Own => None,
            Some(kept) if wanted.version.is_some() => kept.all().find(meant),
            Some(kept) => Some(&kept.now).filter(meant),
            None => None,
        };
        let pinned = match here {
            Some(here) => self.fetched_again(wanted, here)?,
            None => {
                let now = kept.map(|kept| &kept.now);
                let has = now.map(|now| now.version.as_str());
                self.taken(wanted, wanted.version.as_deref().or(has), now)?
            }
        };
        let ready = self.ready(wanted, &pinned)?;
        lock.set(&wanted.id, pinned);
        Ok(ready)
    }

    /// `pinned` with its file on this server, fetched again when it is gone, or taken in when its
    /// owner gave a place for one nobody had looked into.
    fn fetched_again(&self, wanted: &Wanted, pinned: &Pinned) -> anyhow::Result<Pinned> {
        if pinned.seen && self.store().package(&pinned.sha256).is_some() {
            return Ok(pinned.clone());
        }
        let bytes = self.bytes(wanted, &pinned.url).with_context(|| {
            format!(
                "version {} is no longer on this server and cannot be fetched",
                pinned.version
            )
        })?;
        let Some(bytes) = bytes else {
            if pinned.seen {
                bail!("its file is gone, and there is no place to fetch it from");
            }
            return Ok(pinned.clone());
        };
        let hash = sha256(&bytes);
        if hash != pinned.sha256 {
            bail!(
                "{} is another file than version {} was when this server took it (SHA-256 {hash}, not {}), so it is not used. Write another version, or, if you trust the new file, give the mod another name, such as [mod.{}-new]: it then counts as a new mod",
                self.place(wanted, &pinned.url),
                pinned.version,
                pinned.sha256,
                wanted.id
            );
        }
        let mut pinned = pinned.clone();
        self.look_into(&mut pinned, &bytes)?;
        Ok(pinned)
    }

    /// Judges the `bytes` of `pinned` and keeps them.
    fn look_into(&self, pinned: &mut Pinned, bytes: &[u8]) -> anyhow::Result<()> {
        let judged = judge(&pinned.file, bytes, MAX_UNPACKED);
        pinned.program = is_program(&judged.verdict)?;
        pinned.seen = true;
        pinned.size = bytes.len() as u64;
        pinned.blake3 = romevi_session::resource::hash(bytes);
        if pinned.source == Source::Own.to_string() {
            let says = Manifest::of(&judged.manifests);
            for (known, said) in [
                (&mut pinned.name, says.name),
                (&mut pinned.creator, says.creator),
                (&mut pinned.version, says.version),
            ] {
                if known.is_empty() {
                    *known = said;
                }
            }
        }
        self.store().keep(&pinned.sha256, bytes)
    }

    /// What holds the file of `wanted`, for its owner.
    fn place(&self, wanted: &Wanted, address: &str) -> String {
        match (&wanted.path, &wanted.second) {
            (Some(path), _) => path.clone(),
            (None, Some(second)) if address.is_empty() => second.clone(),
            _ => address.to_owned(),
        }
    }

    /// A pinned mod checked and ready, unless it is blocked or nobody can fetch it.
    pub(super) fn ready(&self, wanted: &Wanted, pinned: &Pinned) -> anyhow::Result<Mod> {
        let ready = prepare(wanted, pinned, &self.store())?;
        if let Some(why) = self.blocked.and_then(|list| blocks(list, &ready)) {
            bail!("ROME VI blocked it: {why}");
        }
        let row = &ready.row;
        let alone = row.deliver == Deliver::Source && row.second.is_none();
        if row.vicemods.is_some() && alone && self.off(&wanted.source).is_some() {
            bail!(
                "players cannot fetch it: {}. Write another place, second = \"https://...\", or let this server hand it out: path = \"my-mods/its-file.zip\" and permission = true",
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

    /// `version` of the mod `wanted`, or its newest, fetched and checked; `now` is the one it
    /// takes the place of.
    fn taken(
        &self,
        wanted: &Wanted,
        version: Option<&str>,
        now: Option<&Pinned>,
    ) -> anyhow::Result<Pinned> {
        if wanted.source == Source::Own {
            return self.fetched(wanted, own(wanted), None);
        }
        let found = self.found(wanted, version).with_context(|| {
            let which = version.map_or("its newest version".to_owned(), |one| {
                format!("version {one}")
            });
            format!("this server does not have {which}, and it cannot be fetched now. Start again when its site answers, correct its lines, or take it out")
        })?;
        self.fetched(wanted, found, now)
    }

    /// What its source says of `version`, or of the newest one.
    pub(super) fn found(&self, wanted: &Wanted, version: Option<&str>) -> anyhow::Result<Found> {
        find(self.web, &wanted.source, version, wanted.file.as_deref())
    }

    /// `found` of the mod `wanted`, fetched and checked; `now` is the one it takes the place of.
    pub(super) fn fetched(
        &self,
        wanted: &Wanted,
        mut found: Found,
        now: Option<&Pinned>,
    ) -> anyhow::Result<Pinned> {
        if let Some(now) = now.filter(|now| !now.creator.eq_ignore_ascii_case(&found.creator)) {
            bail!(
                "it is by {} now, not by {}. If that is right, give the mod another name, such as [mod.{}-new]: it then counts as a new mod",
                found.creator,
                now.creator,
                wanted.id
            );
        }
        let from = wanted.source.origin(&found.page);
        let vice = matches!(from, Source::ViceMods(_));
        if let Some(why) = self.off(&from).filter(|_| !vice) {
            bail!("nothing new comes from there now: {why}");
        }
        if let Some(size) = found.size.filter(|size| *size > MAX_PACKAGE) {
            bail!("its file has {size} bytes; a mod has at most {MAX_PACKAGE}");
        }
        let bytes = self.bytes(wanted, &found.url)?;
        let told = found.sha256.take().filter(|hash| is_sha256(hash));
        let hash = bytes.as_deref().map(sha256).or_else(|| told.clone());
        let hash = hash.context("nobody tells its SHA-256")?;
        if let Some(told) = told.filter(|told| *told != hash) {
            bail!(
                "{} is not the file of version {}: it has the SHA-256 {hash}, not {told}",
                self.place(wanted, &found.url),
                found.version
            );
        }
        let same = now.filter(|now| now.sha256 == hash && now.version != found.version);
        if let (Some(path), Some(now)) = (&wanted.path, same) {
            bail!(
                "{path} is still the file of version {}: put the one of version {} there",
                now.version,
                found.version
            );
        }
        let mut pinned = Pinned::of(wanted, found, hash);
        if let Some(bytes) = bytes {
            self.look_into(&mut pinned, &bytes)?;
        }
        if pinned.name.is_empty() {
            pinned.name.clone_from(&wanted.id);
        }
        if pinned.version.is_empty() {
            FIRST_VERSION.clone_into(&mut pinned.version);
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

    /// Delete the files of versions neither the lock file nor `running` names.
    pub(crate) fn tidy(&self, running: &Set) {
        let Ok(lock) = Lock::read(self.folder) else {
            return;
        };
        let kept = lock.mods.values().flat_map(|kept| kept.all());
        let kept = kept.map(|one| one.sha256.clone());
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

/// The version of an own file that nothing names one for.
const FIRST_VERSION: &str = "1";

/// The owner's own file as a source tells of one; what is empty its manifest may say.
fn own(wanted: &Wanted) -> Found {
    let path = wanted.path.as_deref().unwrap_or_default();
    Found {
        version: wanted.version.clone().unwrap_or_default(),
        file: path.rsplit('/').next().unwrap_or(path).to_owned(),
        ..Found::default()
    }
}

/// The bytes of the owner's copy at `path` below the server's folder.
pub(super) fn own_file(folder: &Path, path: &str) -> anyhow::Result<Vec<u8>> {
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
