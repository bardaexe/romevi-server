// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The tables and keys of one file against the registry: each known key becomes a statement,
//! each unknown one a problem that says what was probably meant.
use super::{
    SECRETS_FILE,
    document::Document,
    problems::{Problems, Spot, closest},
    registry::{Place, Registry, Setting, listed},
    retired::retired,
    statement::{Says, Statement},
    typed,
};
use toml::{
    Spanned,
    de::{DeString, DeTable, DeValue},
};

/// The root key that names other files.
pub(super) const INCLUDE: &str = "include";

/// A key of a table with its value.
pub(super) type Entry<'t, 'i> = (&'t Spanned<DeString<'i>>, &'t Spanned<DeValue<'i>>);

/// One file being read.
pub(super) struct Walk<'a> {
    pub(super) registry: &'a Registry,
    pub(super) document: &'a Document,
    /// Whether it is secrets.toml, the one file that holds secrets.
    pub(super) secrets: bool,
    pub(super) statements: &'a mut Vec<Statement>,
    pub(super) problems: &'a mut Problems,
    /// What the log says of keys that are gone.
    pub(super) notes: &'a mut Vec<String>,
}

/// The entries of `table` in the order they are written: the parser keeps them by name.
pub(super) fn entries<'t, 'i>(table: &'t DeTable<'i>) -> Vec<Entry<'t, 'i>> {
    let mut entries: Vec<Entry<'t, 'i>> = table.iter().collect();
    entries.sort_by_key(start);
    entries
}

/// Where an entry begins: its key, or the `[` of its table's line.
fn start((key, value): &Entry<'_, '_>) -> usize {
    key.span().start.min(value.span().start)
}

impl Walk<'_> {
    /// The table at `path` (tables joined by dots; empty for the file's root).
    pub(super) fn table(&mut self, path: &str, table: &DeTable<'_>) {
        for entry in entries(table) {
            let (key, value) = entry;
            let name = key.get_ref().as_ref();
            let spot = self.spot(&entry);
            if let Some(file_key) = self.registry.key_at(path, name) {
                if self.allowed(&spot, file_key.place, file_key.may_be_secret()) {
                    self.file_key(file_key, &spot, value);
                }
            } else if let Some(setting) = self.registry.setting_at(path, name) {
                if self.allowed(&spot, setting.place, setting.secret) {
                    self.setting(setting, value);
                }
            } else if !self.retired(path, &entry) {
                self.nested(path, &entry);
            }
        }
    }

    /// The place of an entry.
    pub(super) fn spot(&self, entry: &Entry<'_, '_>) -> Spot {
        self.document.spot(start(entry))
    }

    /// The place of a value.
    pub(super) fn at(&self, value: &Spanned<DeValue<'_>>) -> Spot {
        self.document.spot(value.span().start)
    }

    pub(super) fn say(&mut self, spot: Spot, says: Says) {
        self.statements.push(Statement { spot, says });
    }

    /// Whether this file may hold the key at `place`: a secret is in secrets.toml only, which
    /// holds nothing else but variables. `may_be_secret`: the key is one of those.
    fn allowed(&mut self, spot: &Spot, place: Place, may_be_secret: bool) -> bool {
        if self.secrets && !may_be_secret {
            let holds = self.secrets_holds();
            let message =
                format!("{SECRETS_FILE} holds only {holds}; {place} belongs in server.toml");
            self.problems.add(spot, message);
            return false;
        }
        let is_secret = self
            .registry
            .setting_at(place.table, place.key)
            .is_some_and(|setting| setting.secret);
        if !self.secrets && is_secret {
            let message = format!(
                "{} belongs in {SECRETS_FILE}, under [{}], so that this file can be shared; move the line there",
                place.key, place.table
            );
            self.problems.add(spot, message);
            return false;
        }
        true
    }

    /// What secrets.toml may hold, as a problem says it.
    fn secrets_holds(&self) -> String {
        let secrets = self.registry.settings().filter(|setting| setting.secret);
        let mut holds: Vec<String> = secrets
            .map(|setting| format!("{} under [{}]", setting.place.key, setting.place.table))
            .collect();
        holds.sort();
        holds.push("[variables]".to_owned());
        listed(&holds.iter().map(String::as_str).collect::<Vec<_>>(), "and")
    }

    fn setting(&mut self, setting: &'static Setting, value: &Spanned<DeValue<'_>>) {
        let spot = self.at(value);
        match typed::text(setting, value.get_ref()) {
            Ok(text) => self.say(spot, Says::Setting(setting, text)),
            Err(why) => self.problems.add(&spot, why),
        }
    }

    /// Whether an entry of the table at `path` is a key that is gone, which is said and skipped.
    pub(super) fn retired(&mut self, path: &str, entry: &Entry<'_, '_>) -> bool {
        let name = entry.0.get_ref().as_ref();
        let Some(says) = retired(path, name) else {
            return false;
        };
        let spot = self.spot(entry);
        self.notes.push(format!("{spot}: {name}: {says}"));
        true
    }

    /// A key of the table at `path` that is neither a setting nor the reader's own: a table
    /// inside it, or nothing the server knows.
    fn nested(&mut self, path: &str, entry: &Entry<'_, '_>) {
        let (key, value) = entry;
        let full = joined(path, key.get_ref());
        if !self.registry.has_table(&full) {
            return self.unknown(path, entry);
        }
        if let DeValue::Table(table) = value.get_ref() {
            return self.table(&full, table);
        }
        let found = typed::kind(value.get_ref());
        let switch = match self.registry.setting_at(&full, "enabled") {
            Some(_) => format!("; its switch is enabled under [{full}]"),
            None => String::new(),
        };
        let spot = self.spot(entry);
        self.problems
            .add(&spot, format!("[{full}] is a table, not {found}{switch}"));
    }

    /// A name the server does not know in the table at `path`.
    fn unknown(&mut self, path: &str, entry: &Entry<'_, '_>) {
        let (key, value) = entry;
        let name = key.get_ref().as_ref();
        let message = if matches!(value.get_ref(), DeValue::Table(_)) {
            self.no_table(&joined(path, name))
        } else if name == INCLUDE {
            "include is written above the first [table] line".to_owned()
        } else {
            self.elsewhere(path, name)
                .unwrap_or_else(|| self.no_key(path, name))
        };
        let spot = self.spot(entry);
        self.problems.add(&spot, message);
    }

    /// Where `name`, written in the table at `path`, belongs, when it is what the console calls
    /// a key or a key of another table.
    fn elsewhere(&self, path: &str, name: &str) -> Option<String> {
        if let Some(place) = self.registry.place_of(name)
            && place.key != name
        {
            return Some(format!(
                "{name} is the console's name; in server.toml it is {} under [{}]",
                place.key, place.table
            ));
        }
        let mut tables: Vec<String> = self
            .registry
            .places()
            .filter(|place| place.key == name && !place.table.is_empty())
            .map(|place| format!("[{}]", place.table))
            .collect();
        if tables.is_empty() {
            return None;
        }
        tables.sort();
        let tables = listed(&tables.iter().map(String::as_str).collect::<Vec<_>>(), "or");
        Some(match path {
            "" => format!("{name} is a key of {tables}: write it below that line"),
            path => format!("{name} is a key of {tables}, not of [{path}]"),
        })
    }

    fn no_table(&self, name: &str) -> String {
        let meant = match closest(name, self.registry.tables()) {
            Some(near) => format!("; did you mean [{near}]?"),
            None => String::new(),
        };
        format!("there is no table [{name}]{meant}")
    }

    fn no_key(&self, path: &str, name: &str) -> String {
        let keys = self.registry.places().filter(|place| place.table == path);
        let meant = meant(name, keys.map(|place| place.key.to_owned()));
        match path {
            "" => format!("{name} is not a key above the first [table] line{meant}"),
            path => format!("[{path}] has no key {name}{meant}"),
        }
    }
}

/// `; did you mean <the nearest of names>?`, or nothing when none is close.
pub(super) fn meant(typed: &str, names: impl IntoIterator<Item = String>) -> String {
    closest(typed, names).map_or_else(String::new, |near| format!("; did you mean {near}?"))
}

/// `table.name`, or the name alone at the root.
pub(super) fn joined(table: &str, name: &str) -> String {
    if table.is_empty() {
        name.to_owned()
    } else {
        format!("{table}.{name}")
    }
}
