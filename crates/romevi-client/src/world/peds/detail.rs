// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server says of a copy besides its task, carried out: its weapon given and selected,
//! its group, outfit and the rest applied.

use romevi_game::spawn::{Creation, Progress};
use romevi_session::entity::{PedDetail, ped_flag};
use serde_json::{Value, json};

use crate::game::native;
use crate::game::{Game, entity as handle};

use super::copies::Armed;

/// Weapon gives started in one frame.
pub(super) const GIVES_PER_FRAME: usize = 1;

/// Select `weapon` on `ped` (`SET_CURRENT_PED_WEAPON` selects only a weapon the ped has).
pub(super) fn select(game: &Game, ped: &Value, weapon: u32) {
    game.run(
        native!("SET_CURRENT_PED_WEAPON"),
        &[
            ped.clone(),
            json!(weapon),
            json!(true),
            json!(0),
            json!(false),
            json!(false),
            json!(0),
        ],
    );
}

/// Once a frame: give the copy `guid` the server's `weapon` (a `WEAPONSPEC_` key) and select
/// it. This build gives a weapon only by a script task, `VI_GIVE_ITEM_TO_PED_ASYNC`
/// (`romevi_game::spawn`); a weapon the game refuses is selected all the same, in case the ped
/// has it, and not asked for again. A weapon taken away (0) stays with the ped: this build has
/// no native that removes one weapon by its key.
pub(super) fn arm(game: &Game, guid: u128, weapon: u32, armed: &mut Armed, gives: &mut usize) {
    match armed {
        Armed::Giving {
            weapon: giving,
            ped: to,
            give,
        } if *giving == weapon && *to == guid => {
            // SAFETY: `Game` is only made inside the script scope on the main thread.
            match unsafe { give.poll(game.image()) } {
                Progress::Waiting => return,
                Progress::Done(_) => {}
                Progress::Failed(error) => {
                    tracing::debug!("weapon {weapon:08X} not given: {error}");
                }
            }
            select(game, &handle(guid), weapon);
            *armed = Armed::Done { weapon, ped: guid };
        }
        Armed::Done {
            weapon: done,
            ped: to,
        } if *done == weapon && *to == guid => {}
        _ if weapon == 0 => *armed = Armed::Unarmed,
        _ => {
            // A give still running for another weapon or ped is left to the game (it stays
            // held, as a creation that never ends does).
            if *gives >= GIVES_PER_FRAME {
                return;
            }
            *gives += 1;
            // SAFETY: as above; `guid` is this game's ped.
            *armed = match unsafe { Creation::give(game.image(), guid, weapon) } {
                Ok(give) => Armed::Giving {
                    weapon,
                    ped: guid,
                    give,
                },
                Err(error) => {
                    tracing::debug!("weapon {weapon:08X} not given: {error}");
                    select(game, &handle(guid), weapon);
                    Armed::Done { weapon, ped: guid }
                }
            };
        }
    }
}

/// Apply what the server decided of a copy (group, health's maximum, flags; the weapon is
/// [`arm`]'s).
pub(super) fn apply(
    game: &Game,
    ped: &Value,
    detail: &PedDetail,
    before: Option<&PedDetail>,
    simulating: bool,
) {
    if before.is_none_or(|b| b.max_health != detail.max_health) {
        game.run(
            native!("SET_PED_MAX_HEALTH"),
            &[ped.clone(), json!(detail.max_health)],
        );
    }
    if detail.group != 0 && before.is_none_or(|b| b.group != detail.group) {
        // A group the game does not have yet takes nobody: it is added first (it adds or
        // finds, so a group already there is kept).
        game.run(native!("ADD_RELATIONSHIP_GROUP"), &[json!(detail.group)]);
        game.run(
            native!("SET_PED_RELATIONSHIP_GROUP_HASH"),
            &[ped.clone(), json!(detail.group)],
        );
    }
    let frozen = detail.flags & ped_flag::FROZEN != 0;
    if before.is_none_or(|b| (b.flags & ped_flag::FROZEN != 0) != frozen) {
        game.run(
            native!("FREEZE_ENTITY_POSITION"),
            &[ped.clone(), json!(frozen)],
        );
    }
    // A copy this game does not simulate is never hurt here; a simulated one as the server
    // says (its hits are claims all the same).
    let invincible = !simulating || detail.flags & ped_flag::INVINCIBLE != 0;
    game.run(
        native!("SET_ENTITY_INVINCIBLE"),
        &[ped.clone(), json!(invincible)],
    );
}
