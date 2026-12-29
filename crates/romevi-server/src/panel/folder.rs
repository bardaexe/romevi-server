// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The files of the server's folder the portal's page may read and change: its .toml files and the
//! text files of its resources. Never the secrets, the databases, the program, or anything outside
//! the folder, also through a link in it.
use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};

use serde::Serialize;
use sha2::{Digest, Sha256};

use super::history;
use super::order::Refusal;
use super::settings::Control;
use crate::config::{CONFIG_FILE, Document, MODS_FILE, Problems, Registry, SECRETS_FILE, Settings};

/// The resources' folder.
pub(crate) const RESOURCES: &str = "resources";
/// The largest file read or written, in bytes: a script; larger ones are edited on the machine.
pub(crate) const MAX_FILE: u64 = 256 * 1024;
/// Who may read a new file where files have such permissions: the server's own user.
#[cfg(unix)]
const OWNER_ONLY: u32 = 0o600;
/// The most files listed.
const MAX_LISTED: usize = 5000;
/// How deep resources' folders are listed.
const MAX_DEPTH: usize = 12;
/// The endings of the resources' files that are text an owner edits.
const TEXTS: [&str; 9] = [
    "toml", "lua", "json", "html", "css", "js", "txt", "md", "sql",
];

/// A file of the list.
#[derive(Debug, Serialize)]
pub(crate) struct Listed {
    pub(crate) path: String,
    pub(crate) bytes: u64,
}

/// The server's folder.
#[derive(Clone)]
pub(crate) struct Folder {
    root: PathBuf,
    config: PathBuf,
    registry: &'static Registry,
}

impl Folder {
    /// The folder of the configuration that begins at `config`.
    pub(crate) fn of(config: &Path, registry: &'static Registry) -> anyhow::Result<Self> {
        let config = config.canonicalize()?;
        let root = config
            .parent()
            .ok_or_else(|| anyhow::anyhow!("the server's folder"))?
            .to_path_buf();
        Ok(Self {
            root,
            config,
            registry,
        })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// The name of the file the configuration begins at.
    pub(crate) fn config_name(&self) -> String {
        self.config.file_name().map_or_else(
            || CONFIG_FILE.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        )
    }

    /// Every file that may be read here, by path.
    pub(crate) fn list(&self) -> Result<Vec<Listed>, Refusal> {
        let mut listed = Vec::new();
        for entry in fs::read_dir(&self.root)?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if allowed(&name) && entry.file_type()?.is_file() {
                listed.push(Listed {
                    bytes: entry.metadata()?.len(),
                    path: name,
                });
            }
        }
        list_below(&self.root.join(RESOURCES), RESOURCES, 0, &mut listed);
        listed.sort_by(|one, other| one.path.cmp(&other.path));
        Ok(listed)
    }

    /// The text of the file `path`.
    pub(crate) fn read(&self, path: &str) -> Result<String, Refusal> {
        let place = self.place(path)?;
        if !place.is_file() {
            return Err(Refusal::missing(format!("there is no file {path}")));
        }
        if fs::metadata(&place)?.len() > MAX_FILE {
            return Err(Refusal::failed(format!(
                "{path} is over {} KiB; edit it on the server's machine",
                MAX_FILE / 1024
            )));
        }
        String::from_utf8(fs::read(&place)?)
            .map_err(|_| Refusal::failed(format!("{path} is not text in UTF-8")))
    }

    /// What is wrong with `text` as the file `path`: one line for each problem.
    pub(crate) fn problems(&self, path: &str, text: &str) -> Result<Vec<String>, Refusal> {
        self.place(path)?;
        if !path.ends_with(".toml") {
            return Ok(Vec::new());
        }
        if path == MODS_FILE {
            let checked = crate::mods::check::check_text(text);
            return Ok(checked
                .err()
                .map(|why| format!("{why:#}"))
                .into_iter()
                .collect());
        }
        if path.contains('/') || !self.counts(path) {
            let document = Document::of(path, text);
            let parsed = document.parse().err().unwrap_or_default();
            let lines = parsed
                .into_iter()
                .map(|(spot, message)| format!("{spot}: {message}"));
            return Ok(lines.collect());
        }
        Ok(self.refused(&[(path.to_owned(), text.to_owned())]))
    }

    /// What is wrong with the configuration as if its files had the texts of `instead`.
    pub(crate) fn refused(&self, instead: &[(String, String)]) -> Vec<String> {
        match Settings::look_with(&self.config, self.registry, instead) {
            Ok(settings) => {
                // What the modules check themselves at the start.
                let read = Control::read(&settings.convars)
                    .map(drop)
                    .and_then(|()| super::settings::Restarts::read(&settings.convars).map(drop));
                read.err()
                    .map(|why| format!("{why:#}"))
                    .into_iter()
                    .collect()
            }
            Err(error) => match error.downcast_ref::<Problems>() {
                Some(problems) => problems.lines().to_vec(),
                None => vec![format!("{error:#}")],
            },
        }
    }

    /// Whether the portal would be allowed something else once the files had the texts of
    /// `instead`: never done for the portal.
    pub(crate) fn changes_control(&self, instead: &[(String, String)]) -> bool {
        let of = |instead: &[(String, String)]| {
            let settings = Settings::look_with(&self.config, self.registry, instead).ok()?;
            Some((Control::read(&settings.convars).ok()?, settings.development))
        };
        // Files that do not read now: only the owner can say what they allow.
        let now = of(&[]);
        now.is_none() || now != of(instead)
    }

    /// Writes `text` as the file `path`, when what is there is still what `seen` names
    /// ([`fingerprint`]; none for a new file). What was there is kept ([`history`]).
    pub(crate) fn write(&self, path: &str, text: &str, seen: Option<&str>) -> Result<(), Refusal> {
        let place = self.place(path)?;
        if text.len() as u64 > MAX_FILE {
            return Err(Refusal::bad(format!(
                "a file is at most {} KiB",
                MAX_FILE / 1024
            )));
        }
        let before = match place.is_file() {
            true => Some(self.read(path)?),
            false => None,
        };
        if before.as_deref().map(fingerprint).as_deref() != seen {
            return Err(Refusal::changed(format!(
                "{path} was changed on the server since you opened it; open it again"
            )));
        }
        let problems = self.problems(path, text)?;
        if let Some(first) = problems.first() {
            return Err(Refusal::bad(format!("not saved: {first}")));
        }
        if self.counts(path) && self.changes_control(&[(path.to_owned(), text.to_owned())]) {
            return Err(control_kept());
        }
        if let Some(before) = &before {
            history::keep(&self.root, path, before)?;
        }
        replace(&place, text.as_bytes())?;
        Ok(())
    }

    /// Whether `path` is a file of the folder itself that the configuration may read.
    fn counts(&self, path: &str) -> bool {
        !path.contains('/') && path.ends_with(".toml") && path != MODS_FILE
    }

    /// Where `path` is, when the portal's page may reach it.
    pub(crate) fn place(&self, path: &str) -> Result<PathBuf, Refusal> {
        let refused = || Refusal::forbidden(format!("{path} is not a file the panel may reach"));
        if !allowed(path) {
            return Err(refused());
        }
        let place = self.root.join(path);
        // The nearest folder that is there decides where the path really leads.
        let mut there = place.as_path();
        while !there.exists() {
            there = there.parent().ok_or_else(refused)?;
        }
        match there.canonicalize()?.starts_with(&self.root) {
            true => Ok(place),
            false => Err(refused()),
        }
    }
}

/// The refusal of a change to `[portal_control]`.
pub(crate) fn control_kept() -> Refusal {
    Refusal::forbidden(
        "[portal_control] and development are changed on the server's machine only, never from the portal",
    )
}

/// Whether `path` names a file of a kind that may be reached: `name.toml` of the folder but the
/// secrets, or a text file below `resources/`.
fn allowed(path: &str) -> bool {
    let plain = !path.contains(['\\', ':', '\0'])
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        && path.split('/').all(sound);
    let Some((_, ending)) = path.rsplit_once('.') else {
        return false;
    };
    plain
        && match path.split_once('/') {
            None => ending == "toml" && !path.eq_ignore_ascii_case(SECRETS_FILE),
            Some((first, _)) => first == RESOURCES && TEXTS.contains(&ending),
        }
}

/// Whether `name` is a file's name everywhere: Windows drops a dot or a space at its end.
pub(crate) fn sound(name: &str) -> bool {
    !name.is_empty() && !name.ends_with(['.', ' ']) && !name.contains(char::is_control)
}

/// The text files below `folder`, called `shown`.
fn list_below(folder: &Path, shown: &str, depth: usize, listed: &mut Vec<Listed>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if listed.len() >= MAX_LISTED {
            return;
        }
        let path = format!("{shown}/{}", entry.file_name().to_string_lossy());
        // A link is neither: it is not followed.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() && depth < MAX_DEPTH {
            list_below(&entry.path(), &path, depth + 1, listed);
        } else if kind.is_file() && allowed(&path) {
            let bytes = entry.metadata().map_or(0, |about| about.len());
            listed.push(Listed { path, bytes });
        }
    }
}

/// What tells one text of a file from another.
pub(crate) fn fingerprint(text: &str) -> String {
    crate::portal::hex(&Sha256::digest(text.as_bytes()))
}

/// Puts `bytes` in place of the file at `place`: written beside it first, so a server that stops
/// halfway leaves the one before whole.
pub(crate) fn replace(place: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = place.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut beside = place.as_os_str().to_owned();
    beside.push(".new");
    let beside = PathBuf::from(beside);
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // Nobody else reads what may be a secret, not even for a moment.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, OWNER_ONLY);
    let mut file = options.open(&beside)?;
    if let Ok(about) = fs::metadata(place) {
        // Who may read it stays as it was (secrets.toml).
        fs::set_permissions(&beside, about.permissions())?;
    }
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&beside, place)
}
