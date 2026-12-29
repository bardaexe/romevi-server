// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The wardrobe table (`data/wardrobes.txt`, made by romevi-docs'
//! `scripts/catalog-wardrobe-table.py` from the game catalog): every ped model's pieces by
//! category, the other colours of its pieces, and its outfits. Six sections of tab-separated
//! rows, numbers in hex: `[categories]` (hash, word, group, zone, flags), `[pieces]` (key,
//! category index, flags), `[wardrobes]` (piece indexes as ranges), `[models]` (model, wardrobe,
//! person), `[variants]` (model, then `position:key,key` for each piece of its wardrobe the
//! game has in other colours than the normal one) and `[outfits]` (model, name, picked,
//! positions in the model's wardrobe, `position:index` for each of its pieces in another colour:
//! the position in the outfit, the index in that piece's colours).

use std::collections::BTreeMap;
use std::sync::LazyLock;

/// The table as shipped.
pub(super) const WARDROBES_TABLE: &str = include_str!("../../../../data/wardrobes.txt");
/// A line that starts with this is a comment.
const COMMENT: char = '#';
/// A field with no value.
const NO_VALUE: &str = "-";
/// The sections, in the order the file holds them.
const SECTIONS: [&str; 6] = [
    "[categories]",
    "[pieces]",
    "[wardrobes]",
    "[models]",
    "[variants]",
    "[outfits]",
];

/// A category of pieces: a hair, a shirt's kind, a tattoo's body zone.
#[derive(Debug, PartialEq)]
pub(crate) struct Category {
    /// Its 32-bit hash.
    pub(crate) hash: u32,
    /// Its word, where the hash is the hash of a known word.
    pub(crate) word: Option<String>,
    /// `face`, `hair`, `makeup`, `tattoo`, `clothing`, `jewellery` or `other`.
    pub(crate) group: String,
    /// A tattoo category's body zone.
    pub(crate) zone: Option<String>,
    /// A category of styles: every person can wear its pieces.
    pub(crate) every_body: bool,
    /// A person wears several of its pieces at once (tattoos).
    pub(crate) several: bool,
}

/// One of the game's outfits for a model.
#[derive(Debug, PartialEq)]
pub(crate) struct Outfit {
    /// The outfit's name hash.
    pub(crate) name: u32,
    /// The game may dress a ped of the model in it by itself.
    pub(crate) picked: bool,
    /// Its pieces (indexes into the table's pieces), in the game's order.
    pub(crate) pieces: Vec<u32>,
    /// Its pieces in another colour than the normal one: (piece index, colour key).
    pub(crate) variants: Vec<(u32, u32)>,
}

/// A ped model: its wardrobe, whether it is a person, its outfits.
#[derive(Debug, PartialEq)]
pub(crate) struct Model {
    wardrobe: usize,
    /// A person: the styles of other people are listed for it.
    pub(crate) person: bool,
    pub(crate) outfits: Vec<Outfit>,
    /// The colour keys of its pieces besides their normal one, by piece index.
    pub(crate) variants: BTreeMap<u32, Vec<u32>>,
}

/// The table, read.
#[derive(Debug, Default)]
pub(crate) struct Table {
    /// In listing order: by group, then by word, then by hash.
    pub(crate) categories: Vec<Category>,
    category_at: BTreeMap<u32, usize>,
    /// Each piece's key, category index and whether the item database holds it, in listing
    /// order.
    pieces: Vec<(u32, usize, bool)>,
    piece_at: BTreeMap<u32, u32>,
    /// Each category's pieces (indexes), in listing order.
    members: Vec<Vec<u32>>,
    /// Each wardrobe's pieces (indexes), in listing order.
    wardrobes: Vec<Vec<u32>>,
    models: BTreeMap<u64, Model>,
}

static WARDROBES: LazyLock<Table> = LazyLock::new(|| {
    parse(WARDROBES_TABLE).unwrap_or_else(|problem| panic!("data/wardrobes.txt: {problem}"))
});

/// The shipped table, read on first use.
pub(crate) fn shipped() -> &'static Table {
    &WARDROBES
}

impl Table {
    /// A model of the table.
    pub(crate) fn model(&self, key: u64) -> Option<&Model> {
        self.models.get(&key)
    }

    /// A model's own pieces (indexes), in listing order.
    pub(crate) fn own(&self, model: &Model) -> &[u32] {
        &self.wardrobes[model.wardrobe]
    }

    /// The index of a category, by its hash.
    pub(crate) fn category_index(&self, hash: u32) -> Option<usize> {
        self.category_at.get(&hash).copied()
    }

    /// The pieces (indexes) of a category, in listing order.
    pub(crate) fn members(&self, category: usize) -> &[u32] {
        &self.members[category]
    }

    /// A piece's key, by its index.
    pub(crate) fn key(&self, piece: u32) -> u32 {
        self.pieces[piece as usize].0
    }

    /// A piece's category index, by the piece's index.
    pub(crate) fn category_of(&self, piece: u32) -> usize {
        self.pieces[piece as usize].1
    }

    /// Whether the game's item database holds a piece (it is always in the game's kit store),
    /// by the piece's index.
    #[cfg(test)]
    pub(crate) fn of_database(&self, piece: u32) -> bool {
        self.pieces[piece as usize].2
    }

    /// The category hash of a piece, by its key.
    pub(crate) fn category_of_key(&self, key: u32) -> Option<u32> {
        let piece = *self.piece_at.get(&key)?;
        Some(self.categories[self.category_of(piece)].hash)
    }

    /// A piece's index, by its key.
    pub(crate) fn piece_index(&self, key: u32) -> Option<u32> {
        self.piece_at.get(&key).copied()
    }

    /// Every outfit of every model.
    #[cfg(test)]
    pub(crate) fn outfits(&self) -> impl Iterator<Item = &Outfit> {
        self.models.values().flat_map(|model| &model.outfits)
    }

    /// How many models the table holds.
    #[cfg(test)]
    pub(crate) fn model_count(&self) -> usize {
        self.models.len()
    }

    /// How many pieces the table holds.
    #[cfg(test)]
    pub(crate) fn piece_count(&self) -> usize {
        self.pieces.len()
    }
}

/// A line's problem, with its number.
fn at(line: usize, problem: impl std::fmt::Display) -> String {
    format!("line {}: {problem}", line + 1)
}

fn hex32(line: usize, field: &str) -> Result<u32, String> {
    u32::from_str_radix(field, 16).map_err(|_| at(line, format!("{field:?} is not 32-bit hex")))
}

fn hex64(line: usize, field: &str) -> Result<u64, String> {
    u64::from_str_radix(field, 16).map_err(|_| at(line, format!("{field:?} is not 64-bit hex")))
}

fn optional(field: &str) -> Option<String> {
    (field != NO_VALUE).then(|| field.to_owned())
}

/// A line's fields; `count` of them or an error.
fn fields<const COUNT: usize>(line: usize, text: &str) -> Result<[&str; COUNT], String> {
    let found: Vec<&str> = text.split('\t').collect();
    found
        .try_into()
        .map_err(|found: Vec<&str>| at(line, format!("{COUNT} fields, not {}", found.len())))
}

/// The table, read; the first line that is not right says why not.
pub(crate) fn parse(text: &str) -> Result<Table, String> {
    let mut table = Table::default();
    let mut section = None;
    for (line, row) in text.lines().enumerate() {
        if row.starts_with(COMMENT) || row.trim().is_empty() {
            continue;
        }
        if let Some(index) = SECTIONS.iter().position(|name| *name == row) {
            let next = section.map_or(0, |current| current + 1);
            if index != next {
                return Err(at(line, format!("{row} out of order")));
            }
            section = Some(index);
            continue;
        }
        match section {
            Some(0) => category(&mut table, line, row)?,
            Some(1) => piece(&mut table, line, row)?,
            Some(2) => wardrobe(&mut table, line, row)?,
            Some(3) => model(&mut table, line, row)?,
            Some(4) => variants(&mut table, line, row)?,
            Some(5) => outfit(&mut table, line, row)?,
            _ => return Err(at(line, "a row before the first section")),
        }
    }
    if section != Some(SECTIONS.len() - 1) {
        return Err(format!(
            "the file ends before {}",
            SECTIONS[SECTIONS.len() - 1]
        ));
    }
    Ok(table)
}

fn category(table: &mut Table, line: usize, row: &str) -> Result<(), String> {
    let [hash, word, group, zone, flags] = fields(line, row)?;
    let hash = hex32(line, hash)?;
    if table
        .category_at
        .insert(hash, table.categories.len())
        .is_some()
    {
        return Err(at(line, "a category listed twice"));
    }
    table.categories.push(Category {
        hash,
        word: optional(word),
        group: group.to_owned(),
        zone: optional(zone),
        every_body: flags.contains('e'),
        several: flags.contains('s'),
    });
    table.members.push(Vec::new());
    Ok(())
}

fn piece(table: &mut Table, line: usize, row: &str) -> Result<(), String> {
    let [key, category, flags] = fields(line, row)?;
    let key = hex32(line, key)?;
    let category = hex32(line, category)? as usize;
    if category >= table.categories.len() {
        return Err(at(line, "a category index past the categories"));
    }
    let index = table.pieces.len() as u32;
    if table.piece_at.insert(key, index).is_some() {
        return Err(at(line, "a piece listed twice"));
    }
    table.pieces.push((key, category, flags.contains('d')));
    table.members[category].push(index);
    Ok(())
}

fn wardrobe(table: &mut Table, line: usize, row: &str) -> Result<(), String> {
    let mut pieces = Vec::new();
    for range in row.split(',').filter(|range| !range.is_empty()) {
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        let (first, last) = (hex32(line, first)?, hex32(line, last)?);
        if last < first || last as usize >= table.pieces.len() {
            return Err(at(
                line,
                format!("the range {range} is not inside the pieces"),
            ));
        }
        if pieces.last().is_some_and(|&previous| previous >= first) {
            return Err(at(line, "ranges out of order"));
        }
        pieces.extend(first..=last);
    }
    table.wardrobes.push(pieces);
    Ok(())
}

fn model(table: &mut Table, line: usize, row: &str) -> Result<(), String> {
    let [key, wardrobe, person] = fields(line, row)?;
    let key = hex64(line, key)?;
    let wardrobe = hex32(line, wardrobe)? as usize;
    if wardrobe >= table.wardrobes.len() {
        return Err(at(line, "a wardrobe that is not listed"));
    }
    let model = Model {
        wardrobe,
        person: person == "h",
        outfits: Vec::new(),
        variants: BTreeMap::new(),
    };
    if table.models.insert(key, model).is_some() {
        return Err(at(line, "a model listed twice"));
    }
    Ok(())
}

fn variants(table: &mut Table, line: usize, row: &str) -> Result<(), String> {
    let mut entries = row.split('\t');
    let key = hex64(line, entries.next().unwrap_or_default())?;
    let model = table
        .models
        .get_mut(&key)
        .ok_or_else(|| at(line, "colours of a model that is not listed"))?;
    let own = &table.wardrobes[model.wardrobe];
    for entry in entries {
        let (position, keys) = entry
            .split_once(':')
            .ok_or_else(|| at(line, format!("{entry:?} is not position:keys")))?;
        let position = hex32(line, position)? as usize;
        let piece = *own
            .get(position)
            .ok_or_else(|| at(line, "a position past the model's wardrobe"))?;
        let keys = keys
            .split(',')
            .map(|key| hex32(line, key))
            .collect::<Result<Vec<u32>, String>>()?;
        if keys.contains(&0) {
            return Err(at(line, "a colour key 0"));
        }
        if model.variants.insert(piece, keys).is_some() {
            return Err(at(line, "a piece's colours listed twice"));
        }
    }
    Ok(())
}

fn outfit(table: &mut Table, line: usize, row: &str) -> Result<(), String> {
    let [key, name, picked, positions, colours] = fields(line, row)?;
    let key = hex64(line, key)?;
    let name = hex32(line, name)?;
    let model = table
        .models
        .get_mut(&key)
        .ok_or_else(|| at(line, "an outfit of a model that is not listed"))?;
    let own = &table.wardrobes[model.wardrobe];
    let mut pieces = Vec::new();
    for position in positions.split(',').filter(|position| !position.is_empty()) {
        let position = hex32(line, position)? as usize;
        let piece = *own
            .get(position)
            .ok_or_else(|| at(line, "a position past the model's wardrobe"))?;
        pieces.push(piece);
    }
    let mut variants = Vec::new();
    for colour in colours.split(',').filter(|colour| *colour != NO_VALUE) {
        let (position, index) = colour
            .split_once(':')
            .ok_or_else(|| at(line, format!("{colour:?} is not position:index")))?;
        let piece = *pieces
            .get(hex32(line, position)? as usize)
            .ok_or_else(|| at(line, "a colour past the outfit's pieces"))?;
        let key = model
            .variants
            .get(&piece)
            .and_then(|keys| keys.get(hex32(line, index).ok()? as usize))
            .ok_or_else(|| at(line, "a colour the piece does not have"))?;
        variants.push((piece, *key));
    }
    model.outfits.push(Outfit {
        name,
        picked: picked == "p",
        pieces,
        variants,
    });
    Ok(())
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;
