// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `romevi-server mod`: the owner enters, checks, updates and removes mods without starting the
//! server. Everything ends in the checks a start makes.

use std::path::Path;

use anyhow::{Context, bail};
use romevi_mods::blocked::VICE_MODS;
use romevi_mods::listing::{Deliver, MAX_ID, Row, valid_id};

use super::blocklist::Keeper;
use super::desk::{Desk, Prepared};
use super::lock::Lock;
use super::now;
use super::places::portwatch;
use super::settings::{self, Wanted, removed, written};
use super::source::Source;
use super::store::{Store, write_whole};
use super::web::{Internet, Web, file_address};

/// What `mod add` is told.
#[derive(Debug, Default)]
pub struct Add {
    /// `github:owner/name` and the like, `portwatch:id`, a page's address, or `own`.
    pub address: String,
    pub id: Option<String>,
    pub version: Option<String>,
    pub file: Option<String>,
    pub path: Option<String>,
    pub second: Option<String>,
    pub license: Option<String>,
    /// The owner says that its creator allows them to hand it on.
    pub permission: bool,
}

const PORTWATCH: &str = "portwatch:";
const PORTWATCH_PAGE: &str = "https://portwatch-vi.xyz/mods/";

/// The mods of the server in `folder`; `portal` has the list of blocked mods.
pub struct Tool<'a> {
    folder: &'a Path,
    web: Box<dyn Web>,
    keeper: Keeper,
    /// What went wrong without stopping anything.
    notes: Vec<String>,
}

impl<'a> Tool<'a> {
    /// Reads the list of blocked mods; without it the one kept counts, and the start of the
    /// server looks again.
    pub fn new(folder: &'a Path, portal: &str) -> Self {
        Self::with_web(folder, portal, Box::new(Internet::new(portal)))
    }

    pub(super) fn with_web(folder: &'a Path, portal: &str, web: Box<dyn Web>) -> Self {
        let now = now();
        let mut keeper = Keeper::new(Store::of(folder).folder(), portal, now);
        let mut notes = Vec::new();
        if let Err(why) = keeper.refresh(web.as_ref(), now) {
            notes.push(format!(
                "the list of blocked mods could not be read ({why:#}); the server reads it when it starts"
            ));
        }
        Self {
            folder,
            web,
            keeper,
            notes,
        }
    }

    /// The list of blocked mods is `list`, as if the portal had said so.
    #[cfg(test)]
    pub(super) fn hears(&mut self, list: romevi_mods::blocked::Blocked) {
        self.keeper.put(list);
    }

    fn desk(&self) -> Desk<'_> {
        Desk {
            folder: self.folder,
            web: self.web.as_ref(),
            blocked: self.keeper.list(),
        }
    }

    /// Enter a mod, once it passes every check together with those already there: what it is, in
    /// words. Nothing is written when it does not.
    pub fn add(&self, add: Add) -> anyhow::Result<String> {
        let source = self.source(&add.address)?;
        let id = match &add.id {
            Some(id) => id.clone(),
            None => id_of(&source, add.path.as_deref()),
        };
        if !valid_id(&id) {
            bail!("name it with --id: small letters, digits, - and _");
        }
        let there = settings::read(self.folder)?;
        if there.iter().any(|one| one.id == id) {
            bail!("{} has a mod {id} already", settings::FILE);
        }
        if let Some(second) = add
            .second
            .as_deref()
            .filter(|second| *second != settings::SERVER)
        {
            file_address(second)?;
        }
        let mut wanted = Wanted::new(&id, source);
        wanted.file = add.file;
        wanted.path = add.path;
        wanted.second = add.second;
        wanted.license = add.license;
        wanted.rights = add.permission;
        let pinned = self.desk().taken(&wanted, add.version.as_deref(), None)?;
        // With a version in its name, the next release's file is found by the same words.
        if let Some(file) = &wanted.file {
            wanted.file = Some(file.replace(&pinned.version, "{version}"));
        }
        let mods = self.folder.join(settings::FILE);
        let before = match std::fs::read_to_string(&mods) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error).context(settings::FILE),
        };
        let mut lock = Lock::read(self.folder)?;
        let locked_before = lock.clone();
        lock.set(&id, pinned);
        lock.write(self.folder)?;
        let text = before.clone().unwrap_or_default();
        let ready = write_whole(&mods, (text + &written(&wanted)).as_bytes())
            .and_then(|()| self.desk().prepare());
        match ready {
            Ok(Prepared { set, .. }) => {
                let row = set.mods.iter().find(|one| one.row.id == id);
                Ok(self.said(row.map(|one| one.row.clone()).into_iter().collect()))
            }
            Err(why) => {
                locked_before.write(self.folder)?;
                match before {
                    Some(text) => write_whole(&mods, text.as_bytes())?,
                    None => std::fs::remove_file(&mods).unwrap_or_default(),
                }
                Err(why.context("it was not added"))
            }
        }
    }

    /// Check every mod as a start of the server does.
    pub fn check(&self) -> anyhow::Result<String> {
        let Prepared { set, notes } = self.desk().prepare()?;
        let mut said = self.said(set.rows());
        for note in notes {
            said.push_str(&format!("Warning: {note}\n"));
        }
        for (id, version) in self.desk().newer()? {
            said.push_str(&format!("{id}: version {version} is out\n"));
        }
        if set.mods.is_empty() {
            said.push_str("This server has no mods.\n");
        }
        Ok(said)
    }

    /// One mod, or every one, takes `version` or its newest.
    pub fn update(&self, id: Option<&str>, version: Option<&str>) -> anyhow::Result<String> {
        let mut said = self.desk().update(id, version)?;
        said.push("A running server takes this after mods_apply, or when it starts again.".into());
        Ok(said.join("\n") + "\n")
    }

    /// Take a mod out of `mods.toml`.
    pub fn remove(&self, id: &str) -> anyhow::Result<String> {
        let mods = self.folder.join(settings::FILE);
        let text = std::fs::read_to_string(&mods).context(settings::FILE)?;
        let text =
            removed(&text, id).with_context(|| format!("{} has no [mod.{id}]", settings::FILE))?;
        write_whole(&mods, text.as_bytes())?;
        Ok(format!(
            "{id} is out of {}. A running server drops it after mods_apply, or when it starts again.\n",
            settings::FILE
        ))
    }

    fn source(&self, address: &str) -> anyhow::Result<Source> {
        let listed = address
            .strip_prefix(PORTWATCH)
            .or_else(|| address.strip_prefix(PORTWATCH_PAGE));
        if let Some(id) = listed {
            return portwatch(self.web.as_ref(), id.trim_end_matches('/'));
        }
        match Source::of_page(address) {
            Some(source) => Ok(source),
            None => Source::parse(address).map_err(anyhow::Error::msg),
        }
    }

    /// Whether players cannot fetch from Vice Mods now, as the portal's list says.
    fn vice_mods_is_off(&self) -> bool {
        let list = self.keeper.list();
        list.is_none_or(|list| list.off(VICE_MODS).is_some())
    }

    /// What the owner has to know of `rows`.
    fn said(&self, rows: Vec<Row>) -> String {
        let mut said = String::new();
        for row in rows {
            let license = if row.license.is_empty() {
                "no licence stated: its creator keeps all rights"
            } else {
                &row.license
            };
            said.push_str(&format!(
                "{}: {} {} by {}\n  licence   {license}\n  size      {} bytes\n  SHA-256   {}\n",
                row.id, row.name, row.version, row.creator, row.size, row.sha256
            ));
            said.push_str(match row.deliver {
                Deliver::Server => "  players get it from this server\n",
                Deliver::Source => "  players fetch it where it is published\n",
            });
            if row.vicemods.is_some() && row.deliver == Deliver::Source && self.vice_mods_is_off() {
                said.push_str(
                    "  Players cannot fetch from Vice Mods yet: they get it from the second place\n",
                );
            }
            said.push_str(if row.program {
                "  a PROGRAM: it runs on every player's PC with all their rights. ROME VI cannot check that it is safe; players are warned and may refuse to join\n"
            } else {
                "  files for the game, no program\n"
            });
        }
        for note in &self.notes {
            said.push_str(&format!("Warning: {note}\n"));
        }
        said
    }
}

/// Whether a server takes `text` as its `mods.toml`: the guides check what they show so.
pub fn check_text(text: &str) -> anyhow::Result<()> {
    settings::parse(text).map(drop)
}

/// Reads `mods.toml` in `folder` without looking at any mod: how many there are.
pub fn count(folder: &Path) -> anyhow::Result<usize> {
    Lock::read(folder)?;
    Ok(settings::read(folder)?.len())
}

/// An id made of the mod's name at its source, or of its file's.
fn id_of(source: &Source, path: Option<&str>) -> String {
    let name = match source {
        Source::Own => path.unwrap_or_default(),
        other => other.path(),
    };
    let name = name.rsplit('/').next().unwrap_or(name);
    let name = match source {
        Source::Own => name.rsplit_once('.').map_or(name, |(stem, _)| stem),
        _ => name,
    };
    let kept = |c: char| match c.to_ascii_lowercase() {
        c if c.is_ascii_alphanumeric() || c == '_' => c,
        _ => '-',
    };
    let id: String = name.chars().map(kept).take(MAX_ID).collect();
    id.trim_matches('-').to_owned()
}
