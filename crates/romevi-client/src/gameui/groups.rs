// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Several options on one thing, as the game's own scripts show them: a group in the game's
//! interaction manager, with an option for each button (`docs/design/GAME-UI.md`, section 4).
//!
//! On a person the options stand in the focus: the player holds the focus button (L2 on a pad)
//! and each has a button. On a thing or a place the game has no focus: they stand there
//! directly. The game picks the buttons by its own inputs, so what is shown is the player's
//! device and their own keys.

use serde_json::{Value, json};

use romevi_game::ui::interaction;

use super::interactions::{Group, Handle, Line, Spot, Style};
use crate::game::{Game, native};

/// The kind of a group in the focus that brings no options of its own.
const FOCUS: u32 = 0xE904_6CE3;
/// The kind of a group on a thing or a place that brings none.
const THINGS: u32 = 0xAF7C_55A7;

/// The options of the focus, in the order they are filled: on a pad Cross, Square, Triangle and
/// Circle (A, X, Y and B). The game has these four.
const FOCUS_OPTIONS: [u32; 4] = [0xFA7C_D27F, 0x7C4E_820A, 0xB001_E5ED, 0xF0D8_9AC9];
/// Those on a thing: Triangle (Y), the button of a plain interaction, so an option keeps it when
/// another joins; then Cross and Square (A and X). The game has no fourth that is shown near.
const THING_OPTIONS: [u32; 3] = [interaction::PLAIN, 0xCE0D_4072, 0x0CEB_E815];

/// What the game's scripts give to take the game's own options off a person, and to give them
/// back.
const AMBIENT_OFF: i32 = 1;
const AMBIENT_ON: i32 = 0;

/// Whether the player can focus on `entity`: a living person who is not in a vehicle.
pub(super) fn person(game: &Game, entity: u128) -> bool {
    let ped = crate::game::entity(entity);
    let not = json!(false);
    game.bool(native!("IS_ENTITY_A_PED"), std::slice::from_ref(&ped))
        && !game.bool(native!("IS_PED_DEAD_OR_DYING"), &[ped.clone(), json!(true)])
        && !game.bool(
            native!("IS_PED_IN_ANY_VEHICLE"),
            &[ped, not.clone(), not.clone(), not],
        )
}

/// Where an interaction or a group is registered: the place, the entity, the offset, and that the
/// offset is in the entity's frame (false, the game takes it for a place in the world).
pub(super) fn place(spot: &Spot) -> [Value; 4] {
    let (position, entity) = match spot.at.entity {
        Some(entity) => ([0.0; 3], crate::game::entity(entity)),
        None => (spot.at.position, Value::Null),
    };
    let offset = spot.at.entity.map_or([0.0; 3], |_| spot.offset);
    [
        crate::game::motion::vector(position),
        entity,
        crate::game::motion::vector(offset),
        json!(true),
    ]
}

/// Make a group at `spot`: its number. On a person the game's own options (greet, threaten, rob)
/// go while ours are there, as its scripts do it.
pub(super) fn open(game: &Game, style: Style, spot: &Spot) -> Option<i32> {
    let kind = if style == Style::Focus { FOCUS } else { THINGS };
    let mut args = vec![json!(kind)];
    args.extend(place(spot));
    args.extend([json!(false), json!(0), json!(false), json!(false)]);
    let id = game.int(native!("_REGISTER_INTERACTION_GROUP"), &args)? as i32;
    if id == 0 {
        return None;
    }
    if style == Style::Focus {
        ambient(game, spot, AMBIENT_OFF);
    }
    Some(id)
}

/// Add the option for button `button` to `group`.
pub(super) fn option(game: &Game, group: &Group, button: usize, line: &Line) -> Option<Handle> {
    let kinds: &[u32] = if group.style == Style::Focus {
        &FOCUS_OPTIONS
    } else {
        &THING_OPTIONS
    };
    let kind = kinds.get(button)?;
    let id = game.int(
        native!("_ADD_INTERACTION_OPTION"),
        &[json!(group.id), json!(kind)],
    )? as i32;
    if id == 0 {
        return None;
    }
    say(game, id, line);
    Some(Handle::Interaction(id))
}

/// Give interaction or option `id` its words, hold and reach, and show it, greyed when it is.
/// Whether the game took it all.
pub(super) fn say(game: &Game, id: i32, line: &Line) -> bool {
    let i = json!(id);
    // SAFETY: on the game's thread, in the features' tick.
    let said = unsafe { interaction::set_words(game.image(), id, &line.words) }
        && (line.hold == 0
            || game.run(
                native!("_SET_PLAYER_ACTION_PROMPT_HOLD_TIMING"),
                &[i.clone(), json!(0), json!(line.hold)],
            ))
        && game.run(
            native!("_SET_PLAYER_ACTION_PROMPT_INTERACT_DISTANCE"),
            &[i.clone(), json!(line.radius)],
        );
    let enabled = if line.greyed {
        game.run(native!("_HALT_INTERACTION"), std::slice::from_ref(&i))
    } else {
        game.run(native!("_GRANT_INTERACTION"), std::slice::from_ref(&i))
    };
    said && enabled && game.run(native!("_INCLUDE_INTERACTION"), &[i])
}

/// Show option `id` no more; it stays made.
pub(super) fn hide(game: &Game, id: i32) -> bool {
    game.run(native!("_INHIBIT_INTERACTION"), &[json!(id)]);
    true
}

/// Name group `id` with text object `text`; whether the game took it.
pub(super) fn name(game: &Game, id: i32, text: i64) -> bool {
    let cells = [u64::from(id as u32), text as u64];
    // The cell is the text object itself, which no buffer can stand for: the raw path.
    // SAFETY: the one address is the object `_CREATE_LOCALIZED_TEXT` just made.
    unsafe {
        game.raw(
            native!("_SET_PLAYER_ACTION_POINT_CONTEXT_NAME"),
            cells.as_slice(),
        )
    }
    .is_some()
}

pub(super) fn alive(game: &Game, id: i32) -> bool {
    game.bool(native!("_IS_INTERACTION_GROUP_VALID"), &[json!(id)])
}

/// Take `group` away, and give a person the game's own options back.
pub(super) fn close(game: &Game, group: &Group) {
    game.run(native!("_UNREGISTER_INTERACTION_GROUP"), &[json!(group.id)]);
    if group.style == Style::Focus {
        ambient(game, &group.spot, AMBIENT_ON);
    }
}

fn ambient(game: &Game, spot: &Spot, off: i32) {
    // Someone who is gone is not given to the native.
    if let Some(entity) = spot.at.entity.filter(|entity| game.valid(*entity)) {
        game.run(
            native!("_DISABLE_PED_AMBIENT_INTERACTIONS"),
            &[crate::game::entity(entity), json!(off)],
        );
    }
}
