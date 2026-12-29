// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `mods.toml`: the mods this server's owner chose, one `[mod.<id>]` table each. Only this file
//! names mods; no command and no resource can add one.

use std::path::Path;

use romevi_mods::judge::names;
use romevi_mods::listing::{Deliver, MAX_MODS, valid_id};
use toml::Spanned;
use toml::de::{DeString, DeTable, DeValue};

use super::keys::{KEYS, MAX_TEXT, SERVER, TABLE, Takes, key};
use super::places::plain;
use super::source::{Source, retired};
use super::web::file_address;
use crate::config::{Document, Problems, closest};

/// The owner's file, beside server.toml.
pub(crate) use crate::config::MODS_FILE as FILE;

/// One mod as its owner wrote it down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub id: String,
    /// The line of its `[mod.<id>]`.
    pub line: usize,
    pub source: Source,
    /// What its owner should change, though it still counts.
    pub warning: Option<String>,
    /// Exactly this one; none: the one the lock file has, else the newest.
    pub version: Option<String>,
    /// Which file of a release, `{version}` standing for its version.
    pub file: Option<String>,
    /// A copy in the server's folder: the file itself of the owner's own mod.
    pub path: Option<String>,
    /// The owner says that they may pass it on.
    pub permission: bool,
    pub deliver: Option<Deliver>,
    /// Another address players may fetch it from, or [`SERVER`].
    pub second: Option<String>,
    pub entry: Vec<String>,
    /// Mods its manifest needs that this server does without.
    pub without: Vec<String>,
}

/// The mods of `folder`'s [`FILE`], in its order; none without the file.
pub(crate) fn read(folder: &Path) -> anyhow::Result<Vec<Wanted>> {
    let path = folder.join(FILE);
    if !path.try_exists().unwrap_or(true) {
        return Ok(Vec::new());
    }
    let document = Document::read(&path, FILE);
    of(&document.map_err(|why| anyhow::anyhow!("{FILE}: {why}"))?)
}

/// What the owner of `mods` should change, a line each.
pub(crate) fn warnings(mods: &[Wanted]) -> Vec<String> {
    let line = |one: &Wanted| {
        let warning = one.warning.as_ref()?;
        Some(format!("{FILE}:{}: [mod.{}]: {warning}", one.line, one.id))
    };
    mods.iter().filter_map(line).collect()
}

/// The mods `text` names, in its order.
pub(crate) fn parse(text: &str) -> anyhow::Result<Vec<Wanted>> {
    of(&Document::of(FILE, text))
}

fn of(document: &Document) -> anyhow::Result<Vec<Wanted>> {
    let mut problems = Problems::default();
    let root = match document.parse() {
        Ok(root) => root,
        Err(errors) => {
            for (spot, why) in &errors {
                problems.add(spot, why);
            }
            return Err(problems.into());
        }
    };
    let mut mods = Vec::new();
    for (name, value) in by_place(root.get_ref()) {
        let at = name.span().start;
        let spot = document.spot(at);
        let tables = match value.get_ref() {
            DeValue::Table(tables) if name.get_ref() == TABLE => tables,
            DeValue::Table(_) => {
                problems.add(
                    &spot,
                    format!("there is no table [{}]; write [mod.benches], with a name of yours for benches", name.get_ref()),
                );
                continue;
            }
            _ => {
                problems.add(
                    &spot,
                    format!(
                        "{} belongs to a mod: write it below its [mod.benches] line",
                        name.get_ref()
                    ),
                );
                continue;
            }
        };
        for (id, one) in by_place(tables) {
            let at = id.span().start;
            let mut reading = Reading {
                document,
                problems: &mut problems,
                id: id.get_ref(),
                at,
            };
            if let Some(wanted) = reading.one(one.get_ref()) {
                mods.push(wanted);
            }
        }
    }
    if mods.len() > MAX_MODS {
        problems.add(
            &document.whole(),
            format!("{} mods; a server has at most {MAX_MODS}", mods.len()),
        );
    }
    if !problems.is_empty() {
        return Err(problems.into());
    }
    Ok(mods)
}

type Entry<'a, 'text> = (&'a Spanned<DeString<'text>>, &'a Spanned<DeValue<'text>>);

/// The entries of `table` as the file has them.
fn by_place<'a, 'text>(table: &'a DeTable<'text>) -> Vec<Entry<'a, 'text>> {
    let mut entries: Vec<_> = table.iter().collect();
    entries.sort_by_key(|(name, _)| name.span().start);
    entries
}

/// One mod being read, and where what is wrong with it goes.
struct Reading<'a> {
    document: &'a Document,
    problems: &'a mut Problems,
    id: &'a str,
    /// Where its name is.
    at: usize,
}

impl Reading<'_> {
    fn wrong(&mut self, at: usize, why: impl std::fmt::Display) {
        let line = format!("[mod.{}]: {why}", self.id);
        self.problems.add(&self.document.spot(at), line);
    }

    /// The mod of table `value`; none when something is wrong with it.
    fn one(&mut self, value: &DeValue<'_>) -> Option<Wanted> {
        if !valid_id(self.id) {
            self.wrong(
                self.at,
                "a mod's name has small letters, digits, - and _, at most 48, such as [mod.benches]",
            );
            return None;
        }
        let DeValue::Table(table) = value else {
            let why = format!("write it as a table: [mod.{}], and its keys below", self.id);
            self.wrong(self.at, why);
            return None;
        };
        let mut wanted = Wanted {
            id: self.id.to_owned(),
            line: self.document.spot(self.at).at.map_or(1, |(line, _)| line),
            source: Source::Own,
            warning: None,
            version: None,
            file: None,
            path: None,
            permission: false,
            deliver: None,
            second: None,
            entry: Vec::new(),
            without: Vec::new(),
        };
        let mut good = true;
        for (name, value) in by_place(table) {
            let set = self::set(&mut wanted, name.get_ref(), value.get_ref());
            if let Err(why) = set {
                self.wrong(name.span().start, why);
                good = false;
            }
        }
        if !good {
            return None;
        }
        if let Err((name, why)) = whole(&wanted, table) {
            let at = table.iter().find(|(key, _)| key.get_ref() == name);
            self.wrong(at.map_or(self.at, |(key, _)| key.span().start), why);
            return None;
        }
        Some(wanted)
    }
}

/// Whether the keys of `wanted` go together: else the key to point at, and why not.
fn whole(wanted: &Wanted, table: &DeTable<'_>) -> Result<(), (&'static str, String)> {
    let has = |name: &str| table.iter().any(|(key, _)| key.get_ref() == name);
    if has("source") {
        return Ok(());
    }
    if !has("path") {
        return Err((
            "source",
            "it says nowhere where the mod is: write source = \"github:someone/benches\", or for a file of your own path = \"my-mods/signs.zip\"".to_owned(),
        ));
    }
    if let Some(name) = ["file", "deliver", "second"]
        .into_iter()
        .find(|name| has(name))
    {
        return Err((
            name,
            format!(
                "{name} is for a mod with source; a file of your own (path) is always handed out by this server"
            ),
        ));
    }
    if !wanted.permission {
        return Err((
            "permission",
            "your server hands this file to players: write permission = true if you made it or its creator allowed it".to_owned(),
        ));
    }
    Ok(())
}

/// The value of a key as its [`Takes`] says.
enum Given {
    Text(String),
    Yes(bool),
    Texts(Vec<String>),
}

fn text(value: &DeValue<'_>) -> Option<String> {
    let DeValue::String(text) = value else {
        return None;
    };
    let text = text.trim();
    let fine =
        !text.is_empty() && text.chars().count() <= MAX_TEXT && !text.chars().any(char::is_control);
    fine.then(|| text.to_owned())
}

fn given(takes: Takes, value: &DeValue<'_>) -> Option<Given> {
    match (takes, value) {
        (Takes::Text, _) => text(value).map(Given::Text),
        (Takes::Word(words), _) => text(value)
            .filter(|text| words.contains(&text.as_str()))
            .map(Given::Text),
        (Takes::Yes, DeValue::Boolean(yes)) => Some(Given::Yes(*yes)),
        (Takes::Yes, _) => None,
        (Takes::Texts, DeValue::Array(items)) => {
            let texts: Option<Vec<String>> =
                items.iter().map(|item| text(item.get_ref())).collect();
            texts.map(Given::Texts)
        }
        (Takes::Texts, _) => text(value).map(|one| Given::Texts(vec![one])),
    }
}

/// Puts `value` at key `name`, or says what to write instead.
fn set(wanted: &mut Wanted, name: &str, value: &DeValue<'_>) -> Result<(), String> {
    let Some(key) = key(name) else {
        let names = || KEYS.iter().map(|key| key.name.to_owned());
        return Err(match closest(name, names()) {
            Some(near) => format!("there is no key {name}; did you mean {near}?"),
            None => format!(
                "there is no key {name}; a mod takes {}",
                names().collect::<Vec<_>>().join(", ")
            ),
        });
    };
    let given = given(key.takes, value).ok_or_else(|| {
        let takes = match key.takes {
            Takes::Text => "text in quotes".to_owned(),
            Takes::Word(words) => format!("\"{}\"", words.join("\" or \"")),
            Takes::Yes => "true or false".to_owned(),
            Takes::Texts => "texts in [ ]".to_owned(),
        };
        format!("{name} takes {takes}, such as {}", key.example)
    })?;
    match (name, given) {
        ("source", Given::Text(text)) => {
            wanted.source = Source::parse(&text)?;
            wanted.warning = retired(&text);
        }
        ("version", Given::Text(text)) => wanted.version = Some(plain(&text)),
        ("file", Given::Text(text)) => wanted.file = Some(text),
        ("path", Given::Text(text)) => wanted.path = Some(own_path(&text)?),
        ("permission", Given::Yes(yes)) => wanted.permission = yes,
        ("deliver", Given::Text(text)) => {
            wanted.deliver = Some(if text == SERVER {
                Deliver::Server
            } else {
                Deliver::Source
            });
        }
        ("second", Given::Text(text)) => {
            if text != SERVER {
                file_address(&text)
                    .map_err(|why| format!("second takes an https address or \"server\": {why}"))?;
            }
            wanted.second = Some(text);
        }
        ("entry", Given::Texts(texts)) => wanted.entry = texts,
        ("without", Given::Texts(texts)) => wanted.without = texts,
        _ => return Err(format!("{name} cannot be read")),
    }
    Ok(())
}

/// A path below the server's folder.
fn own_path(path: &str) -> Result<String, String> {
    let path = path.replace('\\', "/");
    names::check(&path).map_err(|_| {
        "path is a file in the server's folder, such as \"my-mods/our-signs.zip\"".to_owned()
    })?;
    Ok(path)
}
