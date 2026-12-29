// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Wardrobe` (`romevi-script/src/api/wardrobe.lua`): what a ped model can
//! wear, by category, the other colours of its pieces, and the game's outfits for it, from the
//! server's wardrobe table
//! ([`table`]). Every answer comes at once, the same for every player, with nobody online.

mod order;
mod table;

pub(crate) use order::in_order;

use romevi_script::mlua::{self, Lua, Table as LuaTable};

use table::{Category, Table};

/// A category as a model lists it: how many pieces, how many of them its own.
#[derive(Debug, PartialEq)]
pub(crate) struct Listed<'table> {
    pub(crate) category: &'table Category,
    /// How many pieces [`pieces`] gives.
    pub(crate) count: usize,
    /// How many of them are the model's own.
    pub(crate) own: usize,
}

/// One of the game's outfits for a model, as keys: a whole skin.
#[derive(Debug, PartialEq)]
pub(crate) struct Dressed {
    pub(crate) name: u32,
    pub(crate) picked: bool,
    /// Piece keys, in the game's order.
    pub(crate) pieces: Vec<u32>,
    /// `(piece key, colour key)` for its pieces in another colour than the normal one.
    pub(crate) variants: Vec<(u32, u32)>,
}

/// A category's own pieces of a model, and whether the styles of other people join them.
fn own_and_others(table: &Table, model: u64, category: usize) -> Option<(Vec<u32>, bool)> {
    let found = table.model(model)?;
    let own: Vec<u32> = table
        .own(found)
        .iter()
        .copied()
        .filter(|&piece| table.category_of(piece) == category)
        .collect();
    let others = found.person && table.categories[category].every_body;
    Some((own, others))
}

/// The categories a model has pieces in, in listing order; empty for a model the table does not
/// have.
pub(crate) fn categories(table: &Table, model: u64) -> Vec<Listed<'_>> {
    let Some(found) = table.model(model) else {
        return Vec::new();
    };
    let mut own = vec![0usize; table.categories.len()];
    for &piece in table.own(found) {
        own[table.category_of(piece)] += 1;
    }
    table
        .categories
        .iter()
        .enumerate()
        .filter_map(|(index, category)| {
            let count = if found.person && category.every_body {
                table.members(index).len()
            } else {
                own[index]
            };
            (count > 0).then_some(Listed {
                category,
                count,
                own: own[index],
            })
        })
        .collect()
}

/// The piece keys of one category a model can wear: its own first, then (for a person, in a
/// category of styles, unless `own_only`) every other piece of the category; each once, in
/// listing order. Empty for an unknown model or category.
pub(crate) fn pieces(table: &Table, model: u64, category: u32, own_only: bool) -> Vec<u32> {
    let Some(index) = table.category_index(category) else {
        return Vec::new();
    };
    let Some((own, others)) = own_and_others(table, model, index) else {
        return Vec::new();
    };
    let mut listed: Vec<u32> = own.iter().map(|&piece| table.key(piece)).collect();
    if others && !own_only {
        listed.extend(
            table
                .members(index)
                .iter()
                .filter(|piece| own.binary_search(piece).is_err())
                .map(|&piece| table.key(piece)),
        );
    }
    listed
}

/// The game's outfits for a model, in the game's order.
pub(crate) fn outfits(table: &Table, model: u64) -> Vec<Dressed> {
    table.model(model).map_or_else(Vec::new, |found| {
        found
            .outfits
            .iter()
            .map(|outfit| Dressed {
                name: outfit.name,
                picked: outfit.picked,
                pieces: outfit
                    .pieces
                    .iter()
                    .map(|&piece| table.key(piece))
                    .collect(),
                variants: outfit
                    .variants
                    .iter()
                    .map(|&(piece, key)| (table.key(piece), key))
                    .collect(),
            })
            .collect()
    })
}

/// The colour keys a model's wardrobe has a piece in besides its normal one, in order; empty
/// for an unknown model or piece, or one known in its normal colour only.
pub(crate) fn variants(table: &Table, model: u64, piece: u32) -> Vec<u32> {
    let found = table.model(model);
    let index = table.piece_index(piece);
    found
        .zip(index)
        .and_then(|(found, index)| found.variants.get(&index))
        .cloned()
        .unwrap_or_default()
}

/// A `WardrobeCategory` table.
fn category_table(lua: &Lua, listed: &Listed) -> mlua::Result<LuaTable> {
    let category = listed.category;
    let row = lua.create_table()?;
    row.set("category", category.hash)?;
    row.set("name", category.word.as_deref())?;
    row.set("group", category.group.as_str())?;
    row.set("zone", category.zone.as_deref())?;
    row.set("count", listed.count)?;
    row.set("own", listed.own)?;
    row.set("everyBody", category.every_body)?;
    row.set("several", category.several)?;
    Ok(row)
}

/// The primitives of the `Wardrobe` group: `wardrobeCategories(model)`,
/// `wardrobePieces(model, category, ownOnly)`, `wardrobeOutfits(model)`,
/// `wardrobeCategory(piece)` and `wardrobeVariants(model, piece)`. The group checks its
/// arguments.
pub(super) fn primitives(lua: &Lua) -> mlua::Result<()> {
    let primitives = romevi_script::primitives(lua)?;
    primitives.set(
        "wardrobeCategories",
        lua.create_function(|lua, model: i64| {
            let rows = categories(table::shipped(), model as u64);
            let list = rows.iter().map(|listed| category_table(lua, listed));
            lua.create_sequence_from(list.collect::<mlua::Result<Vec<_>>>()?)
        })?,
    )?;
    primitives.set(
        "wardrobePieces",
        lua.create_function(|lua, (model, category, own_only): (i64, u32, bool)| {
            lua.create_sequence_from(pieces(table::shipped(), model as u64, category, own_only))
        })?,
    )?;
    primitives.set(
        "wardrobeOutfits",
        lua.create_function(|lua, model: i64| {
            let mut list = Vec::new();
            for outfit in outfits(table::shipped(), model as u64) {
                let row = lua.create_table()?;
                row.set("name", outfit.name)?;
                row.set("picked", outfit.picked)?;
                row.set("pieces", lua.create_sequence_from(outfit.pieces)?)?;
                if !outfit.variants.is_empty() {
                    row.set("variants", lua.create_table_from(outfit.variants)?)?;
                }
                list.push(row);
            }
            lua.create_sequence_from(list)
        })?,
    )?;
    primitives.set(
        "wardrobeCategory",
        lua.create_function(|_, piece: u32| Ok(table::shipped().category_of_key(piece)))?,
    )?;
    primitives.set(
        "wardrobeVariants",
        lua.create_function(|lua, (model, piece): (i64, u32)| {
            lua.create_sequence_from(variants(table::shipped(), model as u64, piece))
        })?,
    )
}

#[cfg(test)]
mod tests;
