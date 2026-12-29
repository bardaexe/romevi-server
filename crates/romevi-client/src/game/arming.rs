// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped of the framework's given a weapon and holding it: the copies of shared peds and the
//! stand-ins of other players.

use std::time::Instant;

use romevi_game::spawn::{Creation, Progress};
use serde_json::{Value, json};

use crate::game::disarm::{Step, Taking};
use crate::game::native;
use crate::game::{Game, entity as handle};

/// Giving a copy the server's weapon: which weapon, to which of this game's peds.
#[derive(Default)]
pub(crate) enum Armed {
    #[default]
    Unarmed,
    Giving {
        weapon: u32,
        ped: u128,
        give: Creation,
    },
    /// Given, or refused (then it is not asked again for that ped).
    Done { weapon: u32, ped: u128 },
    /// The weapon it was given is being taken again.
    Taking(Taking),
}

impl Armed {
    /// Whether giving `weapon` (0: none) to `ped` is over.
    pub(crate) fn holds(&self, ped: u128, weapon: u32) -> bool {
        match self {
            Self::Unarmed => weapon == 0,
            Self::Done {
                weapon: done,
                ped: to,
            } => (*done, *to) == (weapon, ped),
            _ => false,
        }
    }
}

/// Weapon gives started in one frame.
pub(crate) const GIVES_PER_FRAME: usize = 1;

/// Select `weapon` on `ped` (`SET_CURRENT_PED_WEAPON` selects only a weapon the ped has).
pub(crate) fn select(game: &Game, ped: &Value, weapon: u32) {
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
/// has it, and not asked for again. A weapon taken away (0) is taken out of the ped's inventory
/// too ([`Taking`]).
pub(crate) fn arm(game: &Game, guid: u128, weapon: u32, armed: &mut Armed, gives: &mut usize) {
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
        Armed::Done { weapon: given, ped } if weapon == 0 && *ped == guid => {
            *armed = Armed::Taking(Taking::new(*given, guid));
        }
        Armed::Taking(taking) if weapon == 0 && taking.ped == guid => {
            if taking.run(game, Instant::now()) != Step::Going {
                *armed = Armed::Unarmed;
            }
        }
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
