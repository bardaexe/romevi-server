// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The lists of values and flags the natives' parameters take, as `tools/natives/values.py`
//! wrote them from the game's own data.
use crate::model::{ListValue, SeenValues, ValueList, ValueUse};
use anyhow::{Context, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The folder of the four files.
const FOLDER: &str = "crates/romevi-natives/data/natives";

/// A parameter: its native's name and its own.
type Parameter = (&'static str, &'static str);

pub struct Values {
    pub lists: Vec<ValueList>,
    pub uses: BTreeMap<Parameter, ValueUse>,
    pub seen: BTreeMap<Parameter, SeenValues>,
}

pub fn read(root: &Path) -> anyhow::Result<Values> {
    let mut by_list = read_values(root)?;
    let mut lists = Vec::new();
    for [id, title, kind, about, example, members] in rows(root, "value-lists.tsv")? {
        ensure!(
            matches!(kind.as_str(), "values" | "flags" | "names"),
            "value-lists.tsv: {id} is of no known kind"
        );
        let values = by_list
            .remove(&id)
            .with_context(|| format!("values.tsv: {id} has no values"))?;
        lists.push(ValueList {
            id,
            title,
            kind,
            about,
            example: filled(example),
            members: members.split_whitespace().map(str::to_owned).collect(),
            values,
        });
    }
    if let Some(id) = by_list.keys().next() {
        bail!("values.tsv: {id} is not in value-lists.tsv");
    }
    let known: BTreeSet<&str> = lists.iter().map(|list| list.id.as_str()).collect();
    let mut uses = BTreeMap::new();
    for [native, parameter, list, sure] in rows(root, "value-uses.tsv")? {
        ensure!(
            known.contains(list.as_str()),
            "value-uses.tsv: no list {list}"
        );
        uses.insert(find(&native, &parameter)?, ValueUse { list, sure });
    }
    let mut seen = BTreeMap::new();
    for [native, parameter, kind, values] in rows(root, "values-seen.tsv")? {
        let values = values
            .split(' ')
            .map(str::parse::<i64>)
            .collect::<Result<Vec<i64>, _>>()
            .with_context(|| format!("values-seen.tsv: {native}.{parameter}"))?;
        seen.insert(find(&native, &parameter)?, SeenValues { kind, values });
    }
    Ok(Values { lists, uses, seen })
}

fn read_values(root: &Path) -> anyhow::Result<BTreeMap<String, Vec<ListValue>>> {
    let mut lists = BTreeMap::<String, Vec<ListValue>>::new();
    for [list, value, name, sure, meaning] in rows(root, "values.tsv")? {
        let value = value
            .parse::<i64>()
            .with_context(|| format!("values.tsv: {list} {value}"))?;
        lists.entry(list).or_default().push(ListValue {
            value,
            name: filled(name),
            sure: filled(sure),
            meaning: filled(meaning),
        });
    }
    Ok(lists)
}

/// A parameter of the natives table.
fn find(native: &str, parameter: &str) -> anyhow::Result<Parameter> {
    let found = romevi_natives::table()
        .find(native)
        .with_context(|| format!("{FOLDER}: no native {native}"))?;
    let parameter = found
        .parameters
        .iter()
        .find(|p| p.name == parameter)
        .with_context(|| format!("{FOLDER}: {native} takes no {parameter}"))?;
    Ok((found.name, parameter.name))
}

fn filled(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

/// A file's rows under its header, each of `COLUMNS` cells.
fn rows<const COLUMNS: usize>(root: &Path, file: &str) -> anyhow::Result<Vec<[String; COLUMNS]>> {
    let text = std::fs::read_to_string(root.join(FOLDER).join(file))?;
    text.lines()
        .enumerate()
        .skip(1)
        .map(|(index, line)| {
            let cells: Vec<String> = line.split('\t').map(str::to_owned).collect();
            cells
                .try_into()
                .map_err(|_| anyhow::anyhow!("{file}: line {} is not {COLUMNS} cells", index + 1))
        })
        .collect()
}
