// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The look primitives of `Player` (`player:SetSkin`, `GetSkin`, `ClearSkin`, `PreviewSkin`,
//! `SetSpawnHold`): the rules are `crate::world::looks`, kept in the [`Book`] so a script's call
//! counts at once (a spawn the same handler orders after a hold waits). Each order to a game has
//! a token; the game's answer settles the script's promise through the internal hook
//! [`LOOK_MADE`], which the host fires (`resources::host`).
use super::{Players, book, player_id};
use romevi_script::mlua;
use romevi_session::Look;
use std::sync::Arc;
use std::time::Instant;

/// To server resources: a look order ended. Its arguments: the token, whether the person was
/// made, the pieces the game refused, why it ended without an answer (`'timeout'`, `'gone'`) or
/// nothing, whether a newer one replaced it, and whether the game could not give its height.
pub(in crate::resources) const LOOK_MADE: &str = "romevi:lookMade";

/// A look from a script's model key, pieces and colours (Lua integers: a key past the signed
/// range reads negative; `colours` is a piece then its key, again and again) and its height in
/// centimetres (0: the model's own), or why it is no look.
pub(in crate::resources) fn look(
    model: i64,
    pieces: Vec<i64>,
    colours: Vec<i64>,
    height: i64,
) -> Result<Look, String> {
    let word =
        |value: i64| u32::try_from(value).map_err(|_| format!("{value} is not a 32-bit hash"));
    let pieces = pieces
        .into_iter()
        .map(word)
        .collect::<Result<Vec<u32>, String>>()?;
    let (pairs, rest) = colours.as_chunks::<2>();
    if !rest.is_empty() {
        return Err("a colour needs its piece and its key".to_owned());
    }
    let variants = pairs
        .iter()
        .map(|[piece, key]| Ok((word(*piece)?, word(*key)?)))
        .collect::<Result<Vec<(u32, u32)>, String>>()?;
    let height = u16::try_from(height).map_err(|_| format!("{height} is no height"))?;
    let pieces = super::super::wardrobe::in_order(pieces);
    let look = Look::with_variants(model as u64, pieces, variants).with_height(height);
    look.check().map_err(|problem| problem.to_string())?;
    Ok(look)
}

/// A look's colours as a script reads them: a piece then its key, again and again.
pub(in crate::resources) fn colours(look: &Look) -> Vec<u32> {
    look.variants
        .iter()
        .flat_map(|(piece, key)| [*piece, *key])
        .collect()
}

/// Add the look primitives to `primitives`, for resource `name`.
pub(super) fn looks(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    making(name, lua, primitives, players)?;
    let book_of = Arc::clone(players);
    primitives.set(
        "playerLook",
        lua.create_function(move |_, player: i64| {
            let current = book(&book_of).looks.current(player_id(player)).cloned();
            Ok(match current {
                Some(look) => {
                    let colours = colours(&look);
                    let height = look.height;
                    (
                        Some(look.model as i64),
                        Some(look.pieces),
                        Some(colours),
                        height,
                    )
                }
                None => (None, None, None, 0),
            })
        })?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "setSpawnHold",
        lua.create_function(move |_, (player, held): (i64, bool)| {
            book(&book_of).looks.hold(player_id(player), &owner, held);
            Ok(())
        })?,
    )?;
    Ok(())
}

/// `P.setPlayerLook(player, model, pieces, colours, height)`, `P.clearPlayerLook(player)` and
/// `P.previewPlayerLook(player, model, pieces, colours, height, x, y, z, heading)` (model 0: none;
/// `colours` a piece then its key, again and again; `height` 0: the model's own): the order's token, or nothing and why the
/// look is no look.
fn making(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let book_of = Arc::clone(players);
    primitives.set(
        "setPlayerLook",
        lua.create_function(move |_, args: (i64, i64, Vec<i64>, Vec<i64>, i64)| {
            let (player, model, pieces, colours, height) = args;
            let look = match look(model, pieces, colours, height) {
                Ok(look) => look,
                Err(why) => return Ok((None, Some(why))),
            };
            let player = player_id(player);
            let mut book = book(&book_of);
            let (token, order) = book.looks.become_look(player, look, Instant::now());
            book.order(player, order);
            Ok((Some(token), None))
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "clearPlayerLook",
        lua.create_function(move |_, player: i64| {
            let player = player_id(player);
            let mut book = book(&book_of);
            let (token, order) = book.looks.clear(player, Instant::now());
            book.order(player, order);
            Ok(token)
        })?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "previewPlayerLook",
        lua.create_function(
            move |_, args: (i64, i64, Vec<i64>, Vec<i64>, i64, f32, f32, f32, f32)| {
                let (player, model, pieces, colours, height, x, y, z, heading) = args;
                let shown = match model {
                    0 => None,
                    _ => match look(model, pieces, colours, height) {
                        Ok(look) => Some(look),
                        Err(why) => return Ok((None, Some(why))),
                    },
                };
                let player = player_id(player);
                let mut book = book(&book_of);
                let (token, order) = book.looks.preview(
                    player,
                    &owner,
                    shown.as_ref(),
                    [x, y, z],
                    heading,
                    Instant::now(),
                );
                book.order(player, order);
                Ok((Some(token), None))
            },
        )?,
    )?;
    Ok(())
}

/// Work on the looks the scripts and the host share.
pub(in crate::resources) fn with_looks<R>(
    players: &Players,
    work: impl FnOnce(&mut crate::world::looks::Looks) -> R,
) -> R {
    work(&mut book(players).looks)
}

/// Resource `name` stopped: its spawn holds go, and the people it showed are removed.
pub(super) fn stopped(players: &Players, name: &str) {
    let mut book = book(players);
    let shown = book.looks.stopped(name);
    for player in shown {
        let (_, order) = book
            .looks
            .preview(player, name, None, [0.0; 3], 0.0, Instant::now());
        book.order(player, order);
    }
}
