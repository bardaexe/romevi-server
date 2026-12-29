// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The paints behind `vehicle:SetPaint` (`data/vehicle-paints.tsv`, from the game catalog): the
//! colours, finishes, tints and lights by the game's own names, and the parts each one is. The game has
//! no colour numbers: a paint is a part in a slot of the vehicle for each thing it colours.
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::LazyLock;

use mlua::{Lua, Table, Value};

const PAINTS_TABLE: &str = include_str!("../../../data/vehicle-paints.tsv");
/// A line that starts with this is a comment.
const COMMENT: char = '#';
/// The colour of a row whose name the game gives none.
const NO_COLOUR: &str = "-";

/// A paint: its colour (`RRGGBB`) where the game names one, and its parts, `(slot, part)`.
#[derive(Debug, PartialEq)]
struct Paint {
    colour: Option<String>,
    parts: Vec<(u32, u32)>,
}

/// The paints of each field of `VehiclePaint` (`primary`, `wheels`), by name.
type Paints = BTreeMap<String, BTreeMap<String, Paint>>;

static PAINTS: LazyLock<Paints> = LazyLock::new(|| {
    parse(PAINTS_TABLE).unwrap_or_else(|problem| panic!("data/vehicle-paints.tsv: {problem}"))
});

/// The table, read; the first line that is not a row says why not.
fn parse(text: &str) -> Result<Paints, String> {
    let mut paints = Paints::new();
    let mut field = None;
    let lines = text.lines().enumerate();
    for (index, line) in lines.filter(|(_, line)| !line.starts_with(COMMENT)) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            field = Some(paints.entry(name.to_owned()).or_default());
            continue;
        }
        let wrong = || format!("line {}: not a paint: {line:?}", index + 1);
        let field = field.as_mut().ok_or_else(wrong)?;
        let columns: Vec<&str> = line.split('\t').collect();
        let [name, colour, parts] = columns[..] else {
            return Err(wrong());
        };
        let parts: Option<Vec<(u32, u32)>> = parts.split(' ').map(slot_and_part).collect();
        let paint = Paint {
            colour: (colour != NO_COLOUR).then(|| colour.to_owned()),
            parts: parts.ok_or_else(wrong)?,
        };
        field.insert(name.to_owned(), paint);
    }
    Ok(paints)
}

/// `SLOT:PART`, both in hexadecimal.
fn slot_and_part(text: &str) -> Option<(u32, u32)> {
    let (slot, part) = text.split_once(':')?;
    let key = |text| u32::from_str_radix(text, 16).ok();
    Some((key(slot)?, key(part)?))
}

/// The paint of `field` among `parts`: the one the most of whose parts are there, its first among them,
/// and the fewest missing. A later part counts over an earlier one of its slot.
fn worn<'a>(field: &'a BTreeMap<String, Paint>, parts: &[u32]) -> Option<&'a str> {
    let place = |part: u32| parts.iter().rposition(|other| *other == part);
    field
        .iter()
        .filter_map(|(name, paint)| {
            let first = place(paint.parts.first()?.1)?;
            let there = paint
                .parts
                .iter()
                .filter(|(_, part)| place(*part).is_some());
            let missing = Reverse(paint.parts.len());
            Some(((first, there.count(), missing), name.as_str()))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, name)| name)
}

/// What a change of paint puts on and takes off.
#[derive(Debug, Default, PartialEq)]
struct Change {
    on: Vec<u32>,
    off: Vec<u32>,
}

/// The slots `field` colours: those most of its paints have. A few bring more, as a maker's wheel
/// colour its finish.
fn slots(field: &BTreeMap<String, Paint>) -> Vec<u32> {
    let mut count: BTreeMap<u32, usize> = BTreeMap::new();
    for (slot, _) in field.values().flat_map(|paint| &paint.parts) {
        *count.entry(*slot).or_default() += 1;
    }
    count.retain(|_, paints| *paints * 2 > field.len());
    count.into_keys().collect()
}

/// `field` is painted `name` (none: nothing) on a vehicle with `parts`; none for a name it does not have.
fn repaint(
    field: &BTreeMap<String, Paint>,
    name: Option<&str>,
    parts: &[u32],
    change: &mut Change,
) -> Option<()> {
    let (on, filled): (Vec<u32>, Vec<u32>) = match name {
        Some(name) => {
            let paint = field.get(name)?;
            paint
                .parts
                .iter()
                .map(|(slot, part)| (*part, *slot))
                .unzip()
        }
        None => (Vec::new(), slots(field)),
    };
    let replaced = |part: &u32| {
        let mut all = field.values().flat_map(|paint| &paint.parts);
        all.any(|(slot, other)| other == part && filled.contains(slot))
    };
    let off = parts
        .iter()
        .filter(|part| !on.contains(part) && replaced(part));
    change.off.extend(off);
    change.on.extend(on);
    Some(())
}

/// The fields' names, as a table's keys for messages.
fn names<'a>(lua: &Lua, names: impl Iterator<Item = &'a String>) -> mlua::Result<Table> {
    lua.create_sequence_from(names.map(String::as_str))
}

/// - `vehiclePaints(field)`: `{ { name =, colour = } }` by name, nil for no such field.
/// - `vehiclePaintFields()`: the fields.
/// - `vehiclePaintOf(parts)`: `{ field = name }` of a vehicle with these parts.
/// - `vehicleRepaint(parts, paint)`: what `{ field = name or false }` puts on and takes off, or
///   nil, nil and the field whose name is not one.
pub(super) fn primitives(lua: &Lua, primitives: &Table) -> mlua::Result<()> {
    let list = lua.create_function(|lua, field: String| {
        let Some(paints) = PAINTS.get(&field) else {
            return Ok(None);
        };
        let rows = paints.iter().map(|(name, paint)| {
            let row = lua.create_table()?;
            row.set("name", name.as_str())?;
            row.set("colour", paint.colour.as_deref())?;
            Ok(row)
        });
        let rows: Vec<Table> = rows.collect::<mlua::Result<_>>()?;
        lua.create_sequence_from(rows).map(Some)
    })?;
    primitives.set("vehiclePaints", list)?;
    let fields = lua.create_function(|lua, ()| names(lua, PAINTS.keys()))?;
    primitives.set("vehiclePaintFields", fields)?;
    let paint_of = lua.create_function(|lua, parts: Vec<u32>| {
        let paint = lua.create_table()?;
        for (field, paints) in PAINTS.iter() {
            paint.set(field.as_str(), worn(paints, &parts))?;
        }
        Ok(paint)
    })?;
    primitives.set("vehiclePaintOf", paint_of)?;
    let repaint = lua.create_function(|_, (parts, paint): (Vec<u32>, Table)| {
        let mut change = Change::default();
        for pair in paint.pairs::<String, Value>() {
            let (field, name) = pair?;
            let name = name.as_string().map(|name| name.to_string_lossy());
            let paints = PAINTS.get(&field);
            if paints
                .and_then(|paints| repaint(paints, name.as_deref(), &parts, &mut change))
                .is_none()
            {
                return Ok((None, None, Some(field)));
            }
        }
        Ok((Some(change.on), Some(change.off), None))
    })?;
    primitives.set("vehicleRepaint", repaint)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# a comment\n[primary]\nblue\t0000FF\tA:1 B:2\nred\tFF0000\tA:3 B:4\n\
        [windowTint]\ndark\t-\tC:5\ndarker\t-\tC:5 D:6\n";

    #[test]
    fn a_vehicles_paint_is_read_from_its_parts() {
        let paints = parse(TEXT).unwrap();
        assert_eq!(paints["primary"]["blue"].colour.as_deref(), Some("0000FF"));
        assert_eq!(worn(&paints["primary"], &[9, 1, 2]), Some("blue"));
        assert_eq!(worn(&paints["primary"], &[1, 2, 3, 4]), Some("red"));
        assert_eq!(worn(&paints["primary"], &[2]), None);
        assert_eq!(worn(&paints["windowTint"], &[5, 6]), Some("darker"));
        assert_eq!(worn(&paints["windowTint"], &[5]), Some("dark"));
    }

    #[test]
    fn a_new_paint_takes_the_old_one_off_and_none_takes_all_of_it() {
        let paints = parse(TEXT).unwrap();
        let mut change = Change::default();
        repaint(&paints["primary"], Some("red"), &[1, 2, 9], &mut change).unwrap();
        let red = Change {
            on: vec![3, 4],
            off: vec![1, 2],
        };
        assert_eq!(change, red);
        let mut change = Change::default();
        repaint(&paints["primary"], None, &[1, 5, 4], &mut change).unwrap();
        assert_eq!((change.on, change.off), (vec![], vec![1, 4]));
        assert!(repaint(&paints["primary"], Some("no"), &[], &mut Change::default()).is_none());
    }

    #[test]
    fn a_plain_wheel_colour_leaves_the_finish() {
        let text = "[wheels]\nblue\t-\t1:1\ngold\t-\t1:2 F:7\nred\t-\t1:3\n";
        let paints = parse(text).unwrap();
        for name in [Some("red"), None] {
            let mut change = Change::default();
            repaint(&paints["wheels"], name, &[2, 7], &mut change).unwrap();
            assert_eq!(change.off, [2]);
        }
    }

    #[test]
    fn a_bad_table_says_where() {
        assert!(parse("blue\t-\tA:1\n").unwrap_err().contains("line 1"));
        assert!(
            parse("[primary]\nblue\tA:1\n")
                .unwrap_err()
                .contains("line 2")
        );
        assert!(parse("[primary]\nblue\t-\tA\n").is_err());
    }

    #[test]
    fn the_shipped_table_reads_and_no_part_colours_two_things() {
        let paints = parse(PAINTS_TABLE).expect("the shipped table parses");
        let mut slots = BTreeMap::new();
        for (field, paints) in &paints {
            assert!(!paints.is_empty(), "{field}");
            for paint in paints.values() {
                for (slot, _) in &paint.parts {
                    let other = slots.insert(*slot, field);
                    // A maker's wheel colour brings its finish.
                    let wheels = ["wheels", "wheelFinish"];
                    let both = |a: &String| wheels.contains(&a.as_str());
                    assert!(
                        other.is_none_or(|other| other == field || both(other) && both(field)),
                        "{field}: slot {slot:08X}"
                    );
                }
            }
        }
    }
}
