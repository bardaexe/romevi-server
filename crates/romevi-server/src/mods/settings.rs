// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `mods.toml`: the mods this server's owner chose, one `[mod.<id>]` table each. Only this file
//! names mods; no resource can add one.

use std::path::Path;

use anyhow::{Context, bail};
use romevi_mods::listing::{Deliver, MAX_MODS, clean, valid_id};
use romevi_mods::{is_sha256, judge::names};
use toml::de::{DeTable, DeValue};

use super::places::plain;
use super::source::Source;
use super::web::file_address;

/// The owner's file, beside server.toml.
pub(crate) use crate::config::MODS_FILE as FILE;
const MAX_FILE: u64 = 256 * 1024;
const MAX_TEXT: usize = 300;
/// What `rights` may say: the owner made the mod, or its creator allowed them to pass it on.
const RIGHTS: [&str; 2] = ["own", "permission"];

/// One mod as its owner wrote it down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub id: String,
    pub source: Source,
    /// The version that counts whatever the lock file says.
    pub version: Option<String>,
    /// Which file of a release, `{version}` standing for its version.
    pub file: Option<String>,
    /// A copy in the server's folder: the file itself of `own`, a second place else.
    pub path: Option<String>,
    pub sha256: Option<String>,
    pub name: Option<String>,
    pub creator: Option<String>,
    pub license: Option<String>,
    /// The owner says that they may pass it on.
    pub rights: bool,
    pub deliver: Option<Deliver>,
    /// Another address players may fetch it from, or `server`.
    pub second: Option<String>,
    pub entry: Vec<String>,
    /// Mods its manifest needs that this server does without.
    pub without: Vec<String>,
    pub order: i64,
}

impl Wanted {
    /// A mod with nothing said but where it comes from.
    pub(crate) fn new(id: &str, source: Source) -> Self {
        Self {
            id: id.to_owned(),
            source,
            version: None,
            file: None,
            path: None,
            sha256: None,
            name: None,
            creator: None,
            license: None,
            rights: false,
            deliver: None,
            second: None,
            entry: Vec::new(),
            without: Vec::new(),
            order: 0,
        }
    }
}

/// The mods of `folder`'s [`FILE`], in the order they load; none without the file.
pub(crate) fn read(folder: &Path) -> anyhow::Result<Vec<Wanted>> {
    let path = folder.join(FILE);
    let length = match std::fs::metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        other => other.with_context(|| format!("reading {FILE}"))?.len(),
    };
    if length > MAX_FILE {
        bail!("{FILE} is over {} KiB", MAX_FILE / 1024);
    }
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {FILE}"))?;
    parse(&text)
}

/// The mods `text` names, in the order they load.
pub(crate) fn parse(text: &str) -> anyhow::Result<Vec<Wanted>> {
    let line = |at: usize| text[..at.min(text.len())].matches('\n').count() + 1;
    let (root, errors) = DeTable::parse_recoverable(text);
    if let Some(error) = errors.first() {
        let at = error.span().map_or(1, |span| line(span.start));
        bail!("{FILE}:{at}: {}", error.message());
    }
    let mut mods = Vec::new();
    for (key, value) in root.get_ref() {
        let at = line(key.span().start);
        let DeValue::Table(tables) = value.get_ref() else {
            bail!("{FILE}:{at}: every mod is a table of its own: [mod.benches]");
        };
        if key.get_ref() != "mod" {
            bail!("{FILE}:{at}: only [mod.<id>] tables belong here");
        }
        for (id, one) in tables {
            let at = line(id.span().start);
            let read = one_mod(id.get_ref(), one.get_ref());
            mods.push(read.map_err(|why| anyhow::anyhow!("{FILE}:{at}: {}: {why}", id.get_ref()))?);
        }
    }
    if mods.len() > MAX_MODS {
        bail!("{FILE}: a server has at most {MAX_MODS} mods");
    }
    mods.sort_by(|a: &Wanted, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
    Ok(mods)
}

fn string(value: &DeValue<'_>) -> Result<String, String> {
    match value {
        DeValue::String(text) if text.chars().count() <= MAX_TEXT && !text.trim().is_empty() => {
            Ok(text.trim().to_owned())
        }
        _ => Err("text in quotes, at most 300 characters".to_owned()),
    }
}

fn strings(value: &DeValue<'_>) -> Result<Vec<String>, String> {
    match value {
        DeValue::Array(items) => items.iter().map(|item| string(item.get_ref())).collect(),
        other => string(other).map(|one| vec![one]),
    }
}

/// The table of mod `id`.
fn one_mod(id: &str, value: &DeValue<'_>) -> Result<Wanted, String> {
    if !valid_id(id) {
        return Err("an id is small letters, digits, - and _, at most 48".to_owned());
    }
    let DeValue::Table(table) = value else {
        return Err("a mod is a table".to_owned());
    };
    let mut wanted = Wanted::new(id, Source::Own);
    let mut source = None;
    for (key, value) in table {
        let value = value.get_ref();
        let key: &str = key.get_ref();
        if key == "source" {
            source = Some(string(value).and_then(|text| Source::parse(&text)));
        } else {
            one_key(&mut wanted, key, value).map_err(|why| format!("{key}: {why}"))?;
        }
    }
    wanted.source = source.ok_or("it has no source")??;
    if wanted.source == Source::Own && wanted.path.is_none() {
        return Err("source = \"own\" needs path, a file in the server's folder".to_owned());
    }
    Ok(wanted)
}

fn one_key(wanted: &mut Wanted, key: &str, value: &DeValue<'_>) -> Result<(), String> {
    let shown = |text: String| clean(&text, MAX_TEXT);
    match key {
        "version" => wanted.version = Some(plain(&string(value)?)),
        "file" => wanted.file = Some(string(value)?),
        "path" => wanted.path = Some(own_path(&string(value)?)?),
        "sha256" => {
            let hash = string(value)?.to_ascii_lowercase();
            if !is_sha256(&hash) {
                return Err("a SHA-256 has 64 hex digits".to_owned());
            }
            wanted.sha256 = Some(hash);
        }
        "name" => wanted.name = Some(shown(string(value)?)),
        "creator" => wanted.creator = Some(shown(string(value)?)),
        "license" => wanted.license = Some(shown(string(value)?)),
        "rights" => {
            if !RIGHTS.contains(&string(value)?.as_str()) {
                return Err(
                    "\"own\" (you made it) or \"permission\" (its creator allowed it)".into(),
                );
            }
            wanted.rights = true;
        }
        "deliver" => {
            wanted.deliver = Some(match string(value)?.as_str() {
                "server" => Deliver::Server,
                "source" => Deliver::Source,
                _ => return Err("\"server\" or \"source\"".to_owned()),
            });
        }
        "second" => {
            let second = string(value)?;
            if second != SERVER {
                file_address(&second).map_err(|why| why.to_string())?;
            }
            wanted.second = Some(second);
        }
        "entry" => wanted.entry = strings(value)?,
        "without" => wanted.without = strings(value)?,
        "order" => {
            let DeValue::Integer(number) = value else {
                return Err("a whole number".to_owned());
            };
            let plain = number.as_str().parse::<i64>();
            wanted.order = plain.map_err(|_| "a whole number".to_owned())?;
        }
        _ => return Err("this is no key of a mod".to_owned()),
    }
    Ok(())
}

/// The second source that is this server.
pub(crate) const SERVER: &str = "server";

/// A path below the server's folder.
fn own_path(path: &str) -> Result<String, String> {
    let path = path.replace('\\', "/");
    names::check(&path).map_err(|_| "a path below the server's folder".to_owned())?;
    Ok(path)
}

/// `[mod.<id>]` as `mod add` writes it.
pub(crate) fn written(wanted: &Wanted) -> String {
    let mut text = format!("\n[mod.{}]\n", wanted.id);
    let mut line = |key: &str, value: &str| {
        // JSON's quotes are TOML's for text without control characters, and none is let in.
        let quoted = serde_json::Value::from(clean(value, MAX_TEXT));
        text.push_str(&format!("{key} = {quoted}\n"));
    };
    line("source", &wanted.source.to_string());
    let deliver = wanted.deliver.map(|deliver| match deliver {
        Deliver::Server => SERVER.to_owned(),
        Deliver::Source => "source".to_owned(),
    });
    let rights = wanted.rights.then(|| "permission".to_owned());
    for (key, value) in [
        ("version", &wanted.version),
        ("file", &wanted.file),
        ("path", &wanted.path),
        ("sha256", &wanted.sha256),
        ("name", &wanted.name),
        ("creator", &wanted.creator),
        ("license", &wanted.license),
        ("rights", &rights),
        ("deliver", &deliver),
        ("second", &wanted.second),
    ] {
        if let Some(value) = value {
            line(key, value);
        }
    }
    text
}

/// `text` without the table of mod `id`; none when it has none.
pub(crate) fn removed(text: &str, id: &str) -> Option<String> {
    let header =
        |line: &str| line.split('#').next().unwrap_or_default().trim() == format!("[mod.{id}]");
    let mut kept = Vec::new();
    let (mut inside, mut found) = (false, false);
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with('[') {
            inside = header(line);
            found |= inside;
        }
        if !inside {
            kept.push(line);
        }
    }
    found.then(|| kept.concat())
}
