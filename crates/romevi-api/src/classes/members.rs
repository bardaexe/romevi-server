// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A class's members: functions, methods, properties and hooks, from `[[class]]` and
//! `[[extend]]`.

use super::*;
use crate::{
    build::Problems,
    docs::{self},
    model,
};
use std::collections::BTreeMap;

pub(super) fn member(
    class: &model::Class,
    doc: &docs::Member,
    kind: &str,
    sep: char,
    path: &str,
) -> model::Member {
    model::Member {
        id: member_id(kind, class, sep, &doc.name, doc.side.as_deref()),
        name: doc.name.clone(),
        sides: member_sides(class, doc.side.as_ref()),
        summary: doc.summary.trim().to_owned(),
        description: doc.description.trim().to_owned(),
        params: doc.params.clone(),
        returns: doc.returns.clone(),
        reasons: doc.reasons.clone(),
        waits: doc.waits,
        since: doc.since.clone(),
        see: doc.see.clone(),
        examples: Vec::new(),
        defined_in: path.to_owned(),
    }
}

pub(super) fn add_members(
    class: &mut model::Class,
    (properties, functions, methods, hooks): (
        &[docs::Property],
        &[docs::Member],
        &[docs::Member],
        &[docs::Hook],
    ),
    path: &str,
    problems: &mut Problems,
) {
    for doc in properties {
        class.properties.push(model::Property {
            id: member_id("property", class, '.', &doc.name, doc.side.as_deref()),
            name: doc.name.clone(),
            kind: doc.kind.clone(),
            sides: member_sides(class, doc.side.as_ref()),
            summary: doc.summary.trim().to_owned(),
            description: doc.description.trim().to_owned(),
            since: doc.since.clone(),
            see: doc.see.clone(),
            examples: Vec::new(),
            defined_in: path.to_owned(),
        });
    }
    for doc in functions {
        let entry = member(class, doc, "function", '.', path);
        class.functions.push(entry);
    }
    for doc in methods {
        let entry = member(class, doc, "method", ':', path);
        class.methods.push(entry);
    }
    for doc in hooks {
        add_hook(class, doc, path, problems);
    }
    let entries = member_entries(class);
    check_member_sides(class, &entries, path, problems);
    check_defined_twice(class, &entries, path, problems);
}

fn add_hook(class: &mut model::Class, doc: &docs::Hook, path: &str, problems: &mut Problems) {
    if doc.asks.is_none() {
        problems.add(format!(
            "{path}: hook `{}.{}` does not say whether it asks (asks = true or false)",
            class.name, doc.name
        ));
    }
    class.hooks.push(model::Hook {
        id: member_id("hook", class, '.', &doc.name, doc.side.as_deref()),
        name: doc.name.clone(),
        sides: member_sides(class, doc.side.as_ref()),
        params: doc.params.clone(),
        args: doc.args.clone(),
        asks: doc.asks.unwrap_or(false),
        summary: doc.summary.trim().to_owned(),
        description: doc.description.trim().to_owned(),
        since: doc.since.clone(),
        see: doc.see.clone(),
        examples: Vec::new(),
        defined_in: path.to_owned(),
    });
}

/// A class member of any of the four kinds: its name, sides and file.
type MemberEntry<'a> = (&'a String, &'a Vec<String>, &'a String);

/// Every member of the class: properties, functions, methods, hooks.
fn member_entries(class: &model::Class) -> Vec<MemberEntry<'_>> {
    class
        .properties
        .iter()
        .map(|p| (&p.name, &p.sides, &p.defined_in))
        .chain(
            class
                .functions
                .iter()
                .map(|m| (&m.name, &m.sides, &m.defined_in)),
        )
        .chain(
            class
                .methods
                .iter()
                .map(|m| (&m.name, &m.sides, &m.defined_in)),
        )
        .chain(
            class
                .hooks
                .iter()
                .map(|h| (&h.name, &h.sides, &h.defined_in)),
        )
        .collect::<Vec<_>>()
}

/// Every member is on sides its class has.
fn check_member_sides(
    class: &model::Class,
    entries: &[MemberEntry],
    path: &str,
    problems: &mut Problems,
) {
    let all_sides = |sides: &[String]| sides.iter().all(|s| class.sides.contains(s));
    for (name, sides, _) in entries {
        if !all_sides(sides) {
            problems.add(format!(
                "{path}: `{}.{name}` is on sides {sides:?}, which its class does not have",
                class.name
            ));
        }
    }
}

/// Defined twice: the same name on a side, in any of the four kinds. Reported for the file that
/// adds the second, so each problem is reported once.
fn check_defined_twice(
    class: &model::Class,
    entries: &[MemberEntry],
    path: &str,
    problems: &mut Problems,
) {
    let mut seen: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut lower: BTreeMap<(String, String), String> = BTreeMap::new();
    for (name, sides, defined_in) in entries {
        for side in *sides {
            if let Some(other) = seen.insert(((*name).clone(), side.clone()), (*defined_in).clone())
                && *defined_in == path
            {
                problems.add(format!(
                    "{path}: `{}.{name}` is defined twice for {side} (also in {other})",
                    class.name
                ));
            }
            if let Some(other) =
                lower.insert((name.to_ascii_lowercase(), side.clone()), (*name).clone())
                && other != **name
                && *defined_in == path
            {
                problems.add(format!(
                    "{path}: `{}.{name}` and `{}.{other}` differ only by case",
                    class.name, class.name
                ));
            }
        }
    }
}
