// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Rust half of `api/vehicle.lua`: the upgrades table behind `Vehicle.GetUpgrades`, the
//! performance parts each model takes (`data/vehicle-upgrades.tsv`, from the game catalog); its paints
//! are in `paints`.

mod paints;

use std::collections::BTreeMap;
use std::sync::LazyLock;

use mlua::{Lua, Table};

use crate::runtime::Resource;

/// The table as shipped: a header, then `model, slot, family, level, part` a row.
const UPGRADES_TABLE: &str = include_str!("../../data/vehicle-upgrades.tsv");
/// The header row.
const HEADER: &str = "model\tslot\tfamily\tlevel\tpart";
/// A line that starts with this is a comment.
const COMMENT: char = '#';

/// One slot's parts: a list, or lists by family (turbo, supercharger), each by level.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Slot {
    /// Family → (level, part) pairs, lowest level first. A slot of one list has one family,
    /// named as the slot.
    families: BTreeMap<String, Vec<(u32, String)>>,
}

/// Each model's upgrades by slot, keyed by its 64-bit model key.
pub(crate) type Upgrades = BTreeMap<u64, BTreeMap<String, Slot>>;

static UPGRADES: LazyLock<Upgrades> = LazyLock::new(|| {
    parse(UPGRADES_TABLE).unwrap_or_else(|problem| panic!("data/vehicle-upgrades.tsv: {problem}"))
});

/// The table, read; the first line that is not a row says why not.
pub(crate) fn parse(text: &str) -> Result<Upgrades, String> {
    let mut lines = text
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.starts_with(COMMENT) && !line.trim().is_empty());
    match lines.next() {
        Some((_, HEADER)) => {}
        _ => return Err(format!("the first row must be the header `{HEADER}`")),
    }
    let mut upgrades = Upgrades::new();
    for (index, line) in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        let [model, slot, family, level, part] = fields[..] else {
            return Err(format!(
                "line {}: five fields, not {}",
                index + 1,
                fields.len()
            ));
        };
        let level: u32 = level
            .parse()
            .map_err(|_| format!("line {}: the level {level:?} is not a number", index + 1))?;
        if [model, slot, family, part]
            .iter()
            .any(|field| field.is_empty())
        {
            return Err(format!("line {}: an empty field", index + 1));
        }
        upgrades
            .entry(romevi_natives::model_key(model))
            .or_default()
            .entry(slot.to_owned())
            .or_default()
            .families
            .entry(family.to_owned())
            .or_default()
            .push((level, part.to_owned()));
    }
    for slot in upgrades.values_mut().flat_map(BTreeMap::values_mut) {
        for parts in slot.families.values_mut() {
            parts.sort();
        }
    }
    Ok(upgrades)
}

/// `{ slot = { names } }`, or `{ slot = { family = { names } } }` for a slot of families.
fn table_of(lua: &Lua, slots: &BTreeMap<String, Slot>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for (name, slot) in slots {
        let names = |parts: &Vec<(u32, String)>| {
            lua.create_sequence_from(parts.iter().map(|(_, part)| part.as_str()))
        };
        match slot.families.get(name) {
            Some(parts) if slot.families.len() == 1 => table.set(name.as_str(), names(parts)?)?,
            _ => {
                let families = lua.create_table()?;
                for (family, parts) in &slot.families {
                    families.set(family.as_str(), names(parts)?)?;
                }
                table.set(name.as_str(), families)?;
            }
        }
    }
    Ok(table)
}

/// `vehicleUpgrades(modelKey)`: the model's upgrades, an empty table for a model with none.
pub(crate) fn primitives(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    paints::primitives(lua, primitives)?;
    primitives.set(
        "vehicleUpgrades",
        lua.create_function(|lua, model: i64| match UPGRADES.get(&(model as u64)) {
            Some(slots) => table_of(lua, slots),
            None => lua.create_table(),
        })?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(slot: &Slot, family: &str) -> Vec<String> {
        slot.families[family]
            .iter()
            .map(|(_, part)| part.clone())
            .collect()
    }

    #[test]
    fn rows_are_kept_by_model_slot_and_family_lowest_level_first() {
        let text = "# a comment\nmodel\tslot\tfamily\tlevel\tpart\n\
            car_a\tengine\tengine\t2\tengine_2\n\
            car_a\tengine\tengine\t1\tengine_1\n\
            car_a\tinduction\tturbo\t1\tturbo_1\n\
            car_a\tinduction\tsupercharger\t1\tsupercharger_1\n";
        let upgrades = parse(text).expect("parses");
        let car = &upgrades[&romevi_natives::model_key("car_a")];
        assert_eq!(names(&car["engine"], "engine"), ["engine_1", "engine_2"]);
        assert_eq!(names(&car["induction"], "turbo"), ["turbo_1"]);
        assert_eq!(car["induction"].families.len(), 2);
    }

    #[test]
    fn a_bad_table_says_where() {
        let header = "model\tslot\tfamily\tlevel\tpart\n";
        assert!(parse("car_a\tengine\tengine\t1\tengine_1\n").is_err());
        let short = parse(&format!("{header}car_a\tengine\t1\n")).unwrap_err();
        assert!(short.contains("line 2"), "{short}");
        assert!(parse(&format!("{header}car_a\tengine\tengine\tone\tengine_1\n")).is_err());
        assert!(parse(&format!("{header}car_a\tengine\tengine\t1\t\n")).is_err());
    }

    #[test]
    fn the_shipped_table_reads_and_every_model_has_an_upgrade() {
        let upgrades = parse(UPGRADES_TABLE).expect("the shipped table parses");
        assert!(!upgrades.is_empty());
        assert!(upgrades.values().all(|slots| !slots.is_empty()));
    }

    #[test]
    fn scripts_get_lists_or_families_and_an_unknown_model_nothing() {
        let lua = crate::Sandbox::scratch(false).expect("a state").lua;
        let text = "model\tslot\tfamily\tlevel\tpart\n\
            car_a\tengine\tengine\t1\tengine_1\n\
            car_a\tinduction\tturbo\t1\tturbo_1\n";
        let upgrades = parse(text).expect("parses");
        let table = table_of(&lua, &upgrades[&romevi_natives::model_key("car_a")]).expect("table");
        lua.globals().set("upgrades", table).expect("set");
        let (engine, turbo): (String, String) = lua
            .load("return upgrades.engine[1], upgrades.induction.turbo[1]")
            .eval()
            .expect("runs");
        assert_eq!((engine.as_str(), turbo.as_str()), ("engine_1", "turbo_1"));
        assert!(!UPGRADES.contains_key(&romevi_natives::model_key("no_such_model")));
    }
}
