// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `[permissions.<principal>]`: who belongs to a principal, what it inherits, and what it may
//! and may not do. The tables below `permissions`, joined by dots, are the principal's name:
//! `[permissions.group.admin]` is `group.admin`.
use super::{
    keys::{ALLOW, DENY, INHERITS, MEMBERS, PRINCIPAL_KEYS},
    problems::Spot,
    statement::Says,
    typed,
    walk::{Entry, Walk, entries, joined, meant},
};
use romevi_script::ace::{Ace, Change, check_object, check_principal};
use toml::de::{DeTable, DeValue};

impl Walk<'_> {
    /// The table of `name` (empty for `permissions` itself), written at `spot`: its lists, then
    /// the tables that continue the name.
    pub(super) fn principals(&mut self, name: &str, spot: &Spot, table: &DeTable<'_>) {
        let mut lists = Vec::new();
        let mut tables = Vec::new();
        for entry in entries(table) {
            match entry.1.get_ref() {
                DeValue::Table(table) => tables.push((entry, table)),
                _ => lists.push(entry),
            }
        }
        if !lists.is_empty() {
            self.principal(name, spot, &lists);
        }
        for (entry, table) in tables {
            let spot = self.spot(&entry);
            self.principals(&joined(name, entry.0.get_ref()), &spot, table);
        }
    }

    /// One principal's lists: who joins it and what it joins, then what it may do, then what it
    /// may not.
    fn principal(&mut self, name: &str, spot: &Spot, lists: &[Entry<'_, '_>]) {
        for entry in lists {
            let key = entry.0.get_ref().as_ref();
            if !PRINCIPAL_KEYS.contains(&key) {
                let meant = meant(key, PRINCIPAL_KEYS.map(str::to_owned));
                let message = format!(
                    "a principal has no key {key}; it takes members, inherits, allow and deny{meant}"
                );
                let spot = self.spot(entry);
                self.problems.add(&spot, message);
            }
        }
        if name.is_empty() {
            let message = "these lists belong to a principal: write them under its table, such as [permissions.group.admin]";
            return self.problems.add(spot, message);
        }
        if let Err(why) = check_principal(name) {
            return self.problems.add(spot, why);
        }
        for wanted in PRINCIPAL_KEYS {
            let list = lists.iter().find(|(key, _)| key.get_ref() == wanted);
            if let Some(entry) = list {
                self.list(name, wanted, entry);
            }
        }
    }

    fn list(&mut self, name: &str, key: &str, (_, value): &Entry<'_, '_>) {
        let Some(items) = value.get_ref().as_array() else {
            let spot = self.at(value);
            let found = typed::kind(value.get_ref());
            let message = format!("{key} takes a list of names in quotes, not {found}");
            return self.problems.add(&spot, message);
        };
        for item in items.iter() {
            let spot = self.at(item);
            let change = match item.get_ref().as_str() {
                Some(word) => change(name, key, word),
                None => Err(format!("{key} lists names in quotes")),
            };
            match change {
                Ok(change) => self.say(spot, Says::Permission(change)),
                Err(why) => self.problems.add(&spot, why),
            }
        }
    }
}

/// What `word` in the list `key` of principal `name` changes.
fn change(name: &str, key: &str, word: &str) -> Result<Change, String> {
    if key == MEMBERS || key == INHERITS {
        check_principal(word)?;
        if name == word {
            return Err(format!("{name} cannot inherit from itself"));
        }
        let (child, parent) = if key == MEMBERS {
            (word, name)
        } else {
            (name, word)
        };
        return Ok(Change::AddPrincipal {
            child: child.to_owned(),
            parent: parent.to_owned(),
        });
    }
    check_object(word)?;
    Ok(Change::AddAce(Ace {
        principal: name.to_owned(),
        object: word.to_ascii_lowercase(),
        allow: key == ALLOW,
    }))
}

/// What to write in permissions.toml so that `change`, made on a running server, is still there
/// after a restart: `add "command.kick" to allow under [permissions.group.mod]`.
pub(crate) fn to_keep(change: &Change) -> String {
    let (verb, word, link, list, principal) = match change {
        Change::AddAce(ace) => ("add", &ace.object, "to", ace_list(ace), &ace.principal),
        Change::RemoveAce(ace) => ("take", &ace.object, "out of", ace_list(ace), &ace.principal),
        Change::AddPrincipal { child, parent } => ("add", child, "to", MEMBERS, parent),
        Change::RemovePrincipal { child, parent } => ("take", child, "out of", MEMBERS, parent),
    };
    format!(
        "{verb} \"{word}\" {link} {list} under [{}] in {}",
        table_of(principal),
        super::PERMISSIONS_FILE
    )
}

fn ace_list(ace: &Ace) -> &'static str {
    if ace.allow { ALLOW } else { DENY }
}

/// The table of `principal`: `permissions.group.admin`, with the parts TOML does not take bare
/// in quotes (`permissions.identifier."account:3f2a-77"`).
fn table_of(principal: &str) -> String {
    let mut table = "permissions".to_owned();
    for part in principal.split('.') {
        let bare = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
        table.push('.');
        if !part.is_empty() && part.bytes().all(bare) {
            table.push_str(part);
        } else {
            table.push_str(&typed::string(part));
        }
    }
    table
}
