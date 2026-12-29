// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Templates a server is set up from: a `template.toml`, a `server.toml`, a `permissions.toml` and
//! `resources/`. Three are built in; others come as a zip and wait in `panel/templates` until
//! their files were looked at and the order that uses them names exactly what was looked at.
//!
//! A template decides what the server is, never where it listens or who controls it: [`KEPT`] stay
//! as the server has them. Resources that are there already are not touched.
use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use toml::de::DeTable;

use super::edit;
use super::folder::{Folder, RESOURCES, alone, control_kept, fingerprint, replace};
use super::history::{self, PANEL};
use super::order::Refusal;
use super::unpack::{fits, unpack};
use crate::config::{CONFIG_FILE, PERMISSIONS_FILE, typed};
use romevi_script::manifest;

/// What describes a template.
const ABOUT: &str = "template.toml";
/// The tables of server.toml that stay as they are; a template that has one is refused.
const KEPT: [&str; 6] = [
    "network",
    "portal_control",
    "restarts",
    "database",
    "backups",
    "rcon",
];
/// What the principals of single players begin with, and the one of all players.
const SOMEONE: [&str; 2] = ["identifier.", "player."];
const EVERYONE: &str = "builtin.everyone";
/// How deep a resource may be in category folders.
const MAX_DEPTH: usize = 6;
/// The largest text of a waiting template shown.
const MAX_SHOWN: u64 = 256 * 1024;

macro_rules! built_in {
    ($name:literal) => {
        (
            $name,
            &[
                (
                    ABOUT,
                    include_str!(concat!("../../../../templates/", $name, "/template.toml")),
                ),
                (
                    CONFIG_FILE,
                    include_str!(concat!("../../../../templates/", $name, "/server.toml")),
                ),
                (
                    PERMISSIONS_FILE,
                    include_str!(concat!(
                        "../../../../templates/",
                        $name,
                        "/permissions.toml"
                    )),
                ),
                (
                    "resources/spawn/manifest.toml",
                    include_str!(concat!(
                        "../../../../templates/",
                        $name,
                        "/resources/spawn/manifest.toml"
                    )),
                ),
                (
                    "resources/spawn/server.lua",
                    include_str!(concat!(
                        "../../../../templates/",
                        $name,
                        "/resources/spawn/server.lua"
                    )),
                ),
            ],
        )
    };
}

/// A template's files, by path.
type Texts = &'static [(&'static str, &'static str)];

/// The templates of this program, by name.
pub(super) const BUILT_IN: [(&str, Texts); 3] = [
    built_in!("empty"),
    built_in!("freeroam"),
    built_in!("roleplay"),
];

/// What `template.toml` says.
pub(crate) struct About {
    name: String,
    description: String,
    author: String,
    /// Resources it uses and does not bring.
    needs: Vec<String>,
}

impl About {
    /// The text of a `template.toml`.
    pub(crate) fn read(text: &str) -> Result<Self, Refusal> {
        let parsed = DeTable::parse(text)
            .map_err(|error| Refusal::bad(format!("{ABOUT}: {}", error.message())))?;
        let table = parsed.get_ref();
        let word = |key: &str| {
            let value = table.get(key).and_then(|value| value.get_ref().as_str());
            value.unwrap_or_default().trim().to_owned()
        };
        let needs = table
            .get("needs")
            .and_then(|value| value.get_ref().as_array());
        let needs = needs.into_iter().flat_map(|names| names.iter());
        let about = Self {
            name: word("name"),
            description: word("description"),
            author: word("author"),
            needs: needs
                .filter_map(|name| name.get_ref().as_str().map(str::to_owned))
                .collect(),
        };
        match about.name.is_empty() {
            true => Err(Refusal::bad(format!("{ABOUT} needs a name"))),
            false => Ok(about),
        }
    }
}

/// One file of a template.
#[derive(Debug, Serialize)]
pub(crate) struct FileOf {
    pub(crate) path: String,
    pub(crate) bytes: u64,
    /// It is code that runs on the server or in players' games.
    pub(crate) code: bool,
}

/// A template as the page shows it.
#[derive(Debug, Serialize)]
pub(crate) struct Shown {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) author: String,
    pub(crate) built_in: bool,
    pub(crate) files: Vec<FileOf>,
    /// What tells these files from any others: the order to use the template names it.
    pub(crate) checksum: String,
    /// Resources it brings that this server has already: those here stay.
    pub(crate) here: Vec<String>,
    /// Resources it needs that are neither here nor in it.
    pub(crate) missing: Vec<String>,
}

/// What the owner chose in the set-up.
#[derive(Debug, Deserialize)]
pub(crate) struct Choice {
    pub(crate) template: String,
    pub(crate) checksum: String,
    pub(crate) name: Option<String>,
    pub(crate) max_players: Option<u32>,
}

/// A template's files, wherever they are.
struct Template {
    id: String,
    built_in: bool,
    files: Vec<(String, Vec<u8>)>,
}

impl Template {
    fn open(root: &Path, id: &str) -> Result<Self, Refusal> {
        if let Some((_, files)) = BUILT_IN.iter().find(|(name, _)| *name == id) {
            let files = files
                .iter()
                .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()));
            return Ok(Self {
                id: id.to_owned(),
                built_in: true,
                files: files.collect(),
            });
        }
        let folder = waiting(root, id)?.join("files");
        let mut files = Vec::new();
        gather(&folder, "", &mut files)?;
        if files.is_empty() {
            return Err(Refusal::missing(
                "that template is not on the server any more",
            ));
        }
        files.sort_by(|one, other| one.0.cmp(&other.0));
        Ok(Self {
            id: id.to_owned(),
            built_in: false,
            files,
        })
    }

    fn text(&self, path: &str) -> Option<&str> {
        let (_, bytes) = self.files.iter().find(|(name, _)| name == path)?;
        std::str::from_utf8(bytes).ok()
    }

    fn about(&self) -> Result<About, Refusal> {
        let text = self
            .text(ABOUT)
            .ok_or_else(|| Refusal::bad(format!("a template needs a {ABOUT}")))?;
        About::read(text)
    }

    fn checksum(&self) -> String {
        let mut hash = Sha256::new();
        for (path, bytes) in &self.files {
            // Lengths first, so no two lists of files read the same.
            hash.update((path.len() as u64).to_le_bytes());
            hash.update(path.as_bytes());
            hash.update((bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        }
        crate::portal::hex(&hash.finalize())
    }

    /// The resources it brings: their names and their folders in it.
    fn resources(&self) -> Result<Vec<(String, String)>, Refusal> {
        let mut found: Vec<(String, String)> = Vec::new();
        for (path, _) in &self.files {
            let Some((folder, file)) = path.rsplit_once('/') else {
                continue;
            };
            if manifest::NAMES.contains(&file)
                && folder.starts_with("resources/")
                && let Some((_, name)) = folder.rsplit_once('/')
                && !found.iter().any(|(_, known)| known == folder)
            {
                found.push((name.to_owned(), folder.to_owned()));
            }
        }
        for (_, folder) in &found {
            let inside = |(_, other): &&(String, String)| {
                let rest = folder.strip_prefix(other.as_str());
                rest.is_some_and(|rest| rest.starts_with('/'))
            };
            if let Some((_, outer)) = found.iter().find(inside) {
                return Err(Refusal::bad(format!(
                    "the template has the resource {folder} inside another one, {outer}"
                )));
            }
        }
        Ok(found)
    }

    fn shown(&self, root: &Path) -> Result<Shown, Refusal> {
        let about = self.about()?;
        let here = resources_here(&root.join(RESOURCES));
        let brought = self.resources()?;
        // Some disks take `Chat` for `chat`.
        let is_here = |name: &String| here.iter().any(|one| one.eq_ignore_ascii_case(name));
        let known = |name: &String| is_here(name) || brought.iter().any(|(own, _)| own == name);
        Ok(Shown {
            missing: about
                .needs
                .iter()
                .filter(|name| !known(name))
                .cloned()
                .collect(),
            here: brought
                .iter()
                .map(|(name, _)| name.clone())
                .filter(is_here)
                .collect(),
            id: self.id.clone(),
            name: about.name,
            description: about.description,
            author: about.author,
            built_in: self.built_in,
            checksum: self.checksum(),
            files: self
                .files
                .iter()
                .map(|(path, bytes)| FileOf {
                    code: [".lua", ".js", ".html"]
                        .iter()
                        .any(|end| path.ends_with(end)),
                    path: path.clone(),
                    bytes: bytes.len() as u64,
                })
                .collect(),
        })
    }
}

/// The folder a template from outside waits in; its id is letters and digits only.
pub(super) fn waiting(root: &Path, id: &str) -> Result<PathBuf, Refusal> {
    let plain = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric());
    match plain {
        true => Ok(root.join(PANEL).join("templates").join(id)),
        false => Err(Refusal::bad("that is no template")),
    }
}

/// Removes every template that waits.
pub(super) fn forget_waiting(root: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(root.join(PANEL).join("templates")) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Every file below `folder`, by path.
fn gather(folder: &Path, shown: &str, files: &mut Vec<(String, Vec<u8>)>) -> Result<(), Refusal> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = match shown.is_empty() {
            true => name,
            false => format!("{shown}/{name}"),
        };
        let kind = entry.file_type()?;
        if kind.is_dir() {
            gather(&entry.path(), &path, files)?;
        } else if kind.is_file() && fits(&path) {
            files.push((path, fs::read(entry.path())?));
        }
    }
    Ok(())
}

/// The names of the resources below `folder`, in category folders too.
fn resources_here(folder: &Path) -> Vec<String> {
    fn walk(folder: &Path, depth: usize, found: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten().filter(|entry| entry.path().is_dir()) {
            let path = entry.path();
            if manifest::NAMES.iter().any(|name| path.join(name).is_file()) {
                found.push(entry.file_name().to_string_lossy().into_owned());
            } else if depth < MAX_DEPTH {
                walk(&path, depth + 1, found);
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, 0, &mut found);
    found
}

/// The built-in templates.
pub(super) fn built_in(folder: &Folder) -> Result<Vec<Shown>, Refusal> {
    BUILT_IN
        .iter()
        .map(|(id, _)| Template::open(folder.root(), id)?.shown(folder.root()))
        .collect()
}

/// The template `id` with its files.
pub(super) fn look(folder: &Folder, id: &str) -> Result<Shown, Refusal> {
    Template::open(folder.root(), id)?.shown(folder.root())
}

/// Takes the uploaded zip of the waiting template `id` apart and says what is in it.
pub(super) fn take_apart(folder: &Folder, id: &str, zip: &Path) -> Result<Shown, Refusal> {
    let into = waiting(folder.root(), id)?.join("files");
    let _ = fs::remove_dir_all(&into);
    let taken = unpack(zip, &into).and_then(|()| look(folder, id));
    if taken.is_err() {
        let _ = fs::remove_dir_all(waiting(folder.root(), id)?);
    }
    taken
}

/// The text of one file of the template `id`; none when it is no text.
pub(super) fn file(folder: &Folder, id: &str, path: &str) -> Result<Option<String>, Refusal> {
    let template = Template::open(folder.root(), id)?;
    let Some((_, bytes)) = template.files.iter().find(|(name, _)| name == path) else {
        return Err(Refusal::missing(format!("the template has no {path}")));
    };
    let shown = bytes.len() as u64 <= MAX_SHOWN;
    Ok(shown
        .then(|| String::from_utf8(bytes.clone()).ok())
        .flatten())
}

/// Sets the server up as `choice` of `who` says: the resources that are not here yet, then server.toml and
/// permissions.toml, whose texts before are kept. Gives back the names of the resources that were
/// here and stay as they are. It counts from the next start.
pub(super) fn apply(folder: &Folder, choice: &Choice, who: &str) -> Result<Vec<String>, Refusal> {
    let _alone = alone();
    let root = folder.root();
    let template = Template::open(root, &choice.template)?;
    if template.checksum() != choice.checksum {
        return Err(Refusal::changed(
            "the template is not the one you looked at; open it again",
        ));
    }
    let shown = template.shown(root)?;
    if !shown.missing.is_empty() {
        return Err(Refusal::failed(format!(
            "the template needs resources this server does not have: {}",
            shown.missing.join(", ")
        )));
    }
    let instead = configuration(folder, &template, choice)?;
    if let Some(first) = folder.refused(&instead).first() {
        return Err(Refusal::bad(format!(
            "the template's configuration: {first}"
        )));
    }
    if folder.changes_control(&instead) {
        return Err(control_kept());
    }
    if let Some(why) = opens(folder, &instead) {
        return Err(Refusal::bad(why));
    }
    let mut files = Vec::new();
    for (name, text) in &instead {
        files.push((name, text, folder.place(name)?));
    }
    let mut brought = template.resources()?;
    brought.retain(|(name, _)| !shown.here.contains(name));
    // All of them first: nothing is copied when one cannot be.
    for (_, place) in &brought {
        folder.new_folder(place)?;
    }
    for (_, place) in &brought {
        copy(&template, place, root)?;
    }
    for (name, text, path) in files {
        if let Ok(before) = fs::read_to_string(&path)
            && fingerprint(&before) != fingerprint(text)
        {
            history::keep(root, name, &before)?;
        }
        replace(&path, text.as_bytes())?;
    }
    if !shown.built_in {
        let _ = forget_waiting(root);
    }
    info!(
        "setting",
        "the server was set up from the template {:?} by {who}", shown.name
    );
    Ok(shown.here)
}

/// Why nobody may be set up with the permissions `instead` has: a template from elsewhere says what
/// groups may do, never who is in them, nor that every player may run every command.
fn opens(folder: &Folder, instead: &[(String, String)]) -> Option<String> {
    let permissions = folder.permissions(instead)?;
    let someone = |name: &str| SOMEONE.iter().any(|kind| name.starts_with(kind));
    let named = permissions.aces().any(|ace| someone(&ace.principal))
        || permissions
            .links()
            .any(|(one, other)| someone(one) || someone(other));
    if named {
        return Some("the template's permissions name single players; a template gives rights to groups only".to_owned());
    }
    let everyone = permissions.allowed(&[EVERYONE.to_owned()], "command");
    everyone.then(|| "the template's permissions let every player run every command".to_owned())
}

/// server.toml and permissions.toml as the template has them, with what stays the server's own.
fn configuration(
    folder: &Folder,
    template: &Template,
    choice: &Choice,
) -> Result<Vec<(String, String)>, Refusal> {
    let text = template
        .text(CONFIG_FILE)
        .ok_or_else(|| Refusal::bad(format!("a template needs a {CONFIG_FILE}")))?;
    let brought = edit::top_level(text).map_err(Refusal::bad)?;
    if let Some(table) = KEPT.iter().find(|table| brought.contains_key(**table)) {
        return Err(Refusal::bad(format!(
            "the template sets [{table}], which stays as the server has it"
        )));
    }
    let own = folder.config_name();
    let now = fs::read_to_string(folder.root().join(&own))?;
    let mut text = text.to_owned();
    let not_toml = |why: String| Refusal::bad(format!("the template's {CONFIG_FILE}: {why}"));
    if let Some(name) = &choice.name {
        text = edit::set(&text, "server", "name", &typed::string(name)).map_err(not_toml)?;
    }
    if let Some(slots) = choice.max_players {
        text = edit::set(&text, "server", "max_players", &slots.to_string()).map_err(not_toml)?;
    }
    for table in KEPT {
        let kept = edit::tables(&now, table);
        if !kept.is_empty() {
            text.push('\n');
            text.push_str(&kept);
        }
    }
    // Text that says it in another way than `[table]` lines would be lost without a word.
    let (now, after) = (edit::top_level(&now), edit::top_level(&text));
    if let (Ok(now), Ok(after)) = (now, after)
        && let Some(table) = KEPT
            .iter()
            .find(|table| now.get(**table) != after.get(**table))
    {
        return Err(Refusal::failed(format!(
            "your {own} writes {table} in a way that would not stay; write it as a table, [{table}], first"
        )));
    }
    let mut instead = vec![(own, text)];
    if let Some(permissions) = template.text(PERMISSIONS_FILE) {
        instead.push((PERMISSIONS_FILE.to_owned(), permissions.to_owned()));
    }
    Ok(instead)
}

/// Copies the resource whose folder in the template is `place`.
fn copy(template: &Template, place: &str, root: &Path) -> Result<(), Refusal> {
    let inside = format!("{place}/");
    let files = template.files.iter();
    for (path, bytes) in files.filter(|(path, _)| path.starts_with(&inside)) {
        replace(&root.join(path), bytes)?;
    }
    Ok(())
}
