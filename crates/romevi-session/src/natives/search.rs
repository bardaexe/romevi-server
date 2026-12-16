// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Finding a native by any spelling of its name, and the help a script gets when a name is wrong.

use super::kinds::Native;
use super::table::{Table, domain_name};

/// A name's suggestion may differ by one edit for every this many characters (and one more).
const NAME_EDITS_PER: usize = 3;
/// A call's suggestion may differ by one edit for every this many characters (and one more).
const CALL_EDITS_PER: usize = 4;

/// Edits from one name to the other: a letter added, removed or changed.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(ca != *cb));
            previous = here;
        }
    }
    row[b.len()]
}

/// How names are compared: `SET_ENTITY_HEALTH`, `SetEntityHealth` and `_SET_ENTITY_HEALTH` are
/// the same native.
pub(super) fn squash(name: &str) -> String {
    name.chars()
        .filter(|c| *c != '_')
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

impl Table {
    /// Why `Native.<name>` is no domain, with the closest one.
    pub fn no_domain(&self, name: &str) -> String {
        let upper = name.to_ascii_uppercase();
        if let Some(domain) = self.domains.iter().find(|d| d.namespace == upper) {
            return format!("Native has no {name}. Did you mean {}?", domain.name);
        }
        let best = self
            .domains
            .iter()
            .map(|d| (distance(&d.name, name), &d.name))
            .min();
        match best {
            Some((edits, closest)) if edits <= name.len() / NAME_EDITS_PER + 1 => {
                format!("Native has no {name}. Did you mean {closest}?")
            }
            _ => format!(
                "Native has no {name}: a domain is one of the game's namespaces, such as Ped, Entity or Vehicle"
            ),
        }
    }

    /// The native scripts call `Native.<domain>.<name>`: its one name, exactly, in its own
    /// domain. An error that helps when it is not: the closest name in the domain, the domain
    /// it is in, or the name an older one became.
    pub fn callable(&self, domain: &str, name: &str) -> Result<&Native, String> {
        let Some(found) = self.domain(domain) else {
            return Err(self.no_domain(domain));
        };
        if let Some(native) = self.by_exact.get(name).map(|index| &self.natives[*index]) {
            if native.namespace == found.namespace {
                return Ok(native);
            }
            return Err(format!(
                "{name} is in Native.{}, not in Native.{domain}",
                domain_name(native.namespace)
            ));
        }
        if let Some(native) = self.find(name) {
            if let Some(refusal) = native.refusal() {
                return Err(refusal);
            }
            if native.name != name {
                return Err(format!(
                    "Native.{domain} has no {name}: the native's name is {} (Native.{}.{})",
                    native.name,
                    domain_name(native.namespace),
                    native.name
                ));
            }
        }
        let closest = found
            .natives(self)
            .map(|native| (distance(native.name, name), native.name))
            .min();
        match closest {
            Some((edits, closest)) if edits <= name.len() / CALL_EDITS_PER + 1 => Err(format!(
                "Native.{domain} has no {name}. Did you mean {closest}?"
            )),
            _ => Err(format!("Native.{domain} has no {name}")),
        }
    }

    /// A native by any of its names, in any spelling (`SET_ENTITY_HEALTH`, `SetEntityHealth`),
    /// or by its hash (`0x6C660BB25792A0F9`).
    pub fn find(&self, name: &str) -> Option<&Native> {
        let name = name.rsplit("::").next().unwrap_or(name).trim();
        let digits = name.strip_prefix('_').unwrap_or(name);
        if let Some(digits) = digits
            .strip_prefix("0x")
            .or_else(|| digits.strip_prefix("0X"))
            && let Ok(hash) = u64::from_str_radix(digits, 16)
        {
            return self.by_hash(hash);
        }
        self.by_name
            .get(&squash(name))
            .map(|index| &self.natives[*index])
    }
}
