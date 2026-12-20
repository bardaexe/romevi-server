// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's natives, from `crates/romevi-natives/data/natives.tsv` as the runtime reads it.
use crate::model::{Native, NativeParam, Natives, RefusedName};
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
    let entries: Vec<Native> = table
        .all()
        .iter()
        .map(|native| {
            let refused = if native.denied {
                Some("crash".to_owned())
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
                    })
                    .collect(),
                returns: native.returns.to_owned(),
                confidence: native.confidence.to_owned(),
                aliases: native.aliases.iter().map(|a| (*a).to_owned()).collect(),
                fully_documented: fully_documented(native),
                refused,
                limit: native
                    .limit()
                    .map(|limit| limit.note(native))
                    .or_else(|| native.own_ped_note()),
                docs_page: format!("docs/natives/{}.md", native.namespace),
                examples: Vec::new(),
            }
        })
        .collect();
    Ok(Natives {
        source: "crates/romevi-natives/data/natives.tsv",
        count: entries.len(),
        callable: entries.iter().filter(|n| n.refused.is_none()).count(),
        fully_documented_rule: FULLY_DOCUMENTED_RULE,
        fully_documented: entries.iter().filter(|n| n.fully_documented).count(),
        refused_names: refused_names(root)?,
        entries,
    })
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
