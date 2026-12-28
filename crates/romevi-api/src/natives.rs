// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's natives, from `crates/romevi-natives/data/natives.tsv` as the runtime reads it.
use crate::model::{Native, NativeParam, Natives, RefusedName, StructFields};
use romevi_natives::{Class, GUID_BYTES, Kind, Layout, Parameter};
use std::path::Path;

pub const FULLY_DOCUMENTED_RULE: &str = "The name is `traced`, `corroborated`, `verified-high` or `verified-medium`, the native runs \
(named, not refused), and every parameter and the result have a known type (no `Any`) and a real \
name (not a placeholder such as `p3`, `any0`, `b1` or `entity2`).";

/// A parameter name the table's sources gave by position only (`p3`, `any0`, `b1`).
fn placeholder(name: &str) -> bool {
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    stem.len() < name.len()
        && matches!(
            stem,
            "p" | "a"
                | "any"
                | "arg"
                | "i"
                | "b"
                | "f"
                | "h"
                | "hash"
                | "ref"
                | "entity"
                | "vehicle"
                | "ped"
                | "object"
                | "obj"
                | "outVec"
                | "out"
                | "vec"
                | "str"
                | "s"
                | "u"
                | "v"
        )
}

fn unknown(kind: &str) -> bool {
    kind.trim_end_matches('*') == "Any"
}

pub fn fully_documented(native: &romevi_natives::Native) -> bool {
    matches!(
        native.confidence,
        "traced" | "corroborated" | "verified-high" | "verified-medium"
    ) && native.refusal().is_none()
        && !unknown(native.returns)
        && native
            .parameters
            .iter()
            .all(|p| !placeholder(p.name) && !unknown(p.written))
}

pub fn read(root: &Path) -> anyhow::Result<Natives> {
    let table = romevi_natives::table();
    let mut structs = read_structs(root)?;
    let mut values = crate::values::read(root)?;
    let entries: Vec<Native> = table
        .all()
        .iter()
        .map(|native| {
            let refused = if native.denied {
                Some("crash".to_owned())
            } else if native.framework_only && native.named() {
                Some("framework".to_owned())
            } else if !native.named() {
                Some("unnamed".to_owned())
            } else {
                None
            };
            Native {
                id: format!("ref:native/{}", native.name),
                name: native.name.to_owned(),
                namespace: native.namespace.to_owned(),
                domain: romevi_natives::domain_name(native.namespace),
                hash: format!("0x{:016X}", native.hash),
                params: native
                    .parameters
                    .iter()
                    .map(|p| NativeParam {
                        name: p.name.to_owned(),
                        kind: p.written.to_owned(),
                        buffer: p.layout.as_ref().map(|layout| buffer(p, layout)),
                        guid: takes_guid(p),
                        values: values.uses.remove(&(native.name, p.name)),
                        seen: values.seen.remove(&(native.name, p.name)),
                    })
                    .collect(),
                returns: native.returns.to_owned(),
                confidence: native.confidence.to_owned(),
                aliases: native.aliases.iter().map(|a| (*a).to_owned()).collect(),
                fully_documented: fully_documented(native),
                refused,
                limit: native
                    .limit_note()
                    .or_else(|| native.own_ped_note())
                    .or_else(|| native.entity_kind_note()),
                structs: structs.remove(native.name).unwrap_or_default(),
                docs_page: format!("docs/natives/{}.md", native.namespace),
                examples: Vec::new(),
            }
        })
        .collect();
    if let Some(name) = structs.keys().next() {
        anyhow::bail!("{STRUCTS}: {name} is not a native of the table");
    }
    Ok(Natives {
        source: "crates/romevi-natives/data/natives.tsv",
        count: entries.len(),
        callable: entries.iter().filter(|n| n.refused.is_none()).count(),
        fully_documented_rule: FULLY_DOCUMENTED_RULE,
        fully_documented: entries.iter().filter(|n| n.fully_documented).count(),
        refused_names: refused_names(root)?,
        value_lists: values.lists,
        entries,
    })
}

/// The struct fields the reference shows under a native.
const STRUCTS: &str = "crates/romevi-natives/data/natives/structs.toml";

#[derive(serde::Deserialize)]
struct StructsFile {
    #[serde(rename = "struct")]
    structs: Vec<StructEntry>,
}

#[derive(serde::Deserialize)]
struct StructEntry {
    native: String,
    #[serde(flatten)]
    fields: StructFields,
}

/// `structs.toml`, by native; a parameter the native does not take is an error.
fn read_structs(
    root: &Path,
) -> anyhow::Result<std::collections::BTreeMap<String, Vec<StructFields>>> {
    let file: StructsFile = toml::from_str(&std::fs::read_to_string(root.join(STRUCTS))?)?;
    let table = romevi_natives::table();
    let mut by_native = std::collections::BTreeMap::<String, Vec<StructFields>>::new();
    for entry in file.structs {
        let native = table
            .find(&entry.native)
            .ok_or_else(|| anyhow::anyhow!("{STRUCTS}: no native {}", entry.native))?;
        if !native
            .parameters
            .iter()
            .any(|p| p.name == entry.fields.parameter && matches!(p.kind, Kind::Pointer(_)))
        {
            anyhow::bail!(
                "{STRUCTS}: {} takes no pointer {}",
                entry.native,
                entry.fields.parameter
            );
        }
        by_native
            .entry(entry.native)
            .or_default()
            .push(entry.fields);
    }
    Ok(by_native)
}

/// Whether a pointer parameter takes a handle as a GUID's address.
fn takes_guid(parameter: &Parameter) -> bool {
    parameter
        .layout
        .as_ref()
        .is_some_and(|layout| layout.fill >= GUID_BYTES && layout.class.is_none())
        && parameter.written.starts_with("InventoryGuid")
}

/// A laid-out pointer parameter's line in the reference: what to give it.
fn buffer(parameter: &Parameter, layout: &Layout) -> String {
    if takes_guid(parameter) {
        return "A GUID the native reads: give the handle a native gave for it \
                (`Native.Out('guid')`)."
            .to_owned();
    }
    let mut line = if layout.fill == 0 {
        "A struct the game writes: give `Native.Struct(size)` and read it with `Get`.".to_owned()
    } else {
        format!(
            "A struct the native reads: fill up to {:#X} bytes with `Native.Struct`.",
            layout.fill
        )
    };
    for pointer in &layout.pointers {
        line.push_str(&format!(
            " The field at {pointer:#X} holds an address and stays empty."
        ));
    }
    match &layout.class {
        Some(Class::Size(size)) => line.push_str(&format!(
            " The native checks its class (size {size:#X}): the call makes it, give no class."
        )),
        Some(Class::Hashes(hashes)) => {
            let names: Vec<String> = hashes.iter().map(|hash| format!("{hash:#010X}")).collect();
            line.push_str(&format!(
                " It needs a class, one of {}: `Native.Struct(size, class)`.",
                names.join(", ")
            ));
        }
        None => {}
    }
    line
}

/// "Earlier names that are refused", from the natives reference `tools/natives/generate.py`
/// writes (the spellings are not in the table the runtime reads).
fn refused_names(root: &Path) -> anyhow::Result<Vec<RefusedName>> {
    let text = std::fs::read_to_string(root.join("docs/natives/README.md"))?;
    let Some((_, section)) = text.split_once("## Earlier names that are refused") else {
        return Ok(Vec::new());
    };
    Ok(section
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("- `")?;
            let (name, rest) = rest.split_once("`: is `")?;
            Some(RefusedName {
                name: name.to_owned(),
                is: rest.trim_end_matches('`').to_owned(),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn placeholders() {
        assert!(super::placeholder("p5") && super::placeholder("any0"));
        assert!(!super::placeholder("group1") && !super::placeholder("ped"));
    }
}
