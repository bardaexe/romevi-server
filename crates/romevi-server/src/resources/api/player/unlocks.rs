// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The unlock primitives of `Player` (`player:SetUnlock`, `IsUnlocked`, `GetUnlocks`): this
//! resource's rule for one item in one player's game, over the switch of the item's kind
//! (`unlock_...`). Only with the server's world. An item is the 32-bit hash of its name.
//!
//! - `P.setUnlock(id, item, open)`: `true`, or `false` with `'gone'`, `'unknown-item'` or
//!   `'limit'`. `open` nil takes this resource's rule back.
//! - `P.unlocked(id, item)`: what the player's game is told: a rule, else the switch of the
//!   item's kind; nil for an item of no known kind.
//! - `P.unlocks(id)`: every rule in force, `{ [item] = open }`.
use crate::app::Hub;
use crate::world::features::item_rules::Refused;
use romevi_natives::unlocks::kind_of;
use romevi_script::mlua;
use romevi_session::PlayerId;
use std::sync::Weak;

/// The reason a script is given for a refusal.
fn reason(refused: Refused) -> &'static str {
    match refused {
        Refused::Gone => "gone",
        Refused::UnknownItem => "unknown-item",
        Refused::Limit => "limit",
    }
}

/// What `player`'s game is told of `item`: a resource's rule, else its kind's switch.
fn told(hub: &Hub, player: PlayerId, item: u32) -> Option<bool> {
    let rule = hub.world(|world| world.item_rules.of(player, item));
    rule.or_else(|| hub.features_for(player).switch(kind_of(item)?.setting()))
}

pub(super) fn unlocks(
    resource: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let (hub, resource) = (world.clone(), resource.to_owned());
    primitives.set(
        "setUnlock",
        lua.create_function(move |_, (id, item, open): (u64, u32, Option<bool>)| {
            let Some(shared) = hub.upgrade() else {
                return Ok((false, Some(reason(Refused::Gone))));
            };
            let player = PlayerId::new(id);
            let set = shared.decide(|world| world.set_unlock(&resource, player, item, open));
            Ok(match set {
                Ok(()) => (true, None),
                Err(refused) => (false, Some(reason(refused))),
            })
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "unlocked",
        lua.create_function(move |_, (id, item): (u64, u32)| {
            let shared = hub.upgrade();
            Ok(shared.and_then(|shared| told(&shared, PlayerId::new(id), item)))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "unlocks",
        lua.create_function(move |lua, id: u64| {
            let rules = hub
                .upgrade()
                .map(|shared| shared.world(|world| world.item_rules.all(PlayerId::new(id))));
            lua.create_table_from(rules.unwrap_or_default())
        })?,
    )?;
    Ok(())
}
