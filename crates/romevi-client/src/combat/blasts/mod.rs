// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Explosions, projectiles and fire, this game's side (phase 3 of
//! `docs/design/SERVER-AUTHORITY.md`). The server decides (`romevi-server` `blasts.rs`); this
//! game claims what started in it, shows what the server orders, and never decides damage to
//! players.
//!
//! - **Claims.** The game hooks (`crate::combat::hits`, with `ROMEVI_GAME_HOOKS`) see every
//!   explosion, fire and projectile set-up. [`observe`] turns the ones that started here into
//!   claims: an explosion that was not the server's order and not a stand-in's (`blast.explosion`),
//!   a launch of the local player's once its velocity is measured over two frames
//!   (`blast.projectile`), and a fire that is not spreading from one this game already has
//!   (`blast.fire`). A shared vehicle this game simulates is named by the server's id (its copy,
//!   `crate::world::vehicles`), and its explosion is always claimed (the others' copies cannot go
//!   off by themselves). The game shows its own at once; the session thread sends the claims with
//!   the server's time of what the game was showing.
//! - **Burning.** With the hooks, the local player's burning (`IS_ENTITY_ON_FIRE`) starting and
//!   stopping is told (`blast.burning`): the server burns them while it lasts, fire that spread
//!   here and it never heard of included. Once a session the game tells the server whether its
//!   hooks are on (`game.hooks`, [`hooks_status`]): without them its own fire damage to the
//!   player is not withheld, so the server adds none.
//! - **Orders** ([`tick`], inside `hooks::ordered`): the order `explosion` makes the explosion
//!   (owned by the blamed player's stand-in when there is one) and ends the copy of the
//!   projectile it detonates; `projectile` flies a copy from the thrower's stand-in; `fire` starts
//!   the fire on the player, the stand-in, the vehicle's copy or the ground. They harm no player
//!   here: the local player's explosion and fire damage is withheld (`Policy::withhold_blasts`),
//!   and the server orders it with the order `damage` (`crate::combat::fight`). Without the
//!   hooks an ordered explosion is shown at no damage, and an ordered fire burns the local player
//!   by the game's own damage (the server then adds none).
//! - **Telemetry** records the launches, explosions and fires this game claims, the server's
//!   orders and its refusals (action and decision codes in `crate::platform::telemetry`).

mod claims;
mod leave;
mod local;
mod orders;
mod tick;

#[cfg(test)]
mod tests;

pub(crate) use claims::observe;
pub(crate) use leave::{holds, leave};
pub(crate) use orders::{claims, clear, hooks_status, orders, waiting};
pub(crate) use tick::tick;
