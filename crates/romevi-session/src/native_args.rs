// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The entity, player and handle markers in a native's arguments and an in-game function's
//! arguments, and how a game turns them into its own handles.

use serde_json::{Value, json};

/// A shared entity named by the server's id: the number itself, or `{"entity": id}`.
pub(crate) fn shared_entity(value: &Value) -> Option<crate::entity::EntityId> {
    let number = match value {
        Value::Object(fields) if fields.len() == 1 => fields.get("entity")?.as_u64()?,
        Value::Number(number) => number.as_u64()?,
        _ => return None,
    };
    crate::entity::EntityId::new(number)
}

/// A player named by the server's id, standing for their ped (`{"player": id}`).
pub(crate) fn player_of(value: &Value) -> Option<u64> {
    match value {
        Value::Object(fields) if fields.len() == 1 => fields
            .get(PLAYER)?
            .as_u64()
            .filter(|id| *id > 0 && *id < u64::from(crate::entity::ENTITY_BASE)),
        _ => None,
    }
}

/// The key of the wire form of a player as a native's entity argument: `{"player": id}`.
pub const PLAYER: &str = "player";

/// In a game: turn the shared entities a server's call names (`{"entity": id}`, as [`prepare`]
/// writes them) into the game's own entities for them; `local` finds one. A call naming an
/// entity the game does not have is refused.
pub fn resolve_entities(
    args: &mut [Value],
    local: impl Fn(crate::entity::EntityId) -> Option<u128>,
) -> Result<(), String> {
    resolve_handles(args, local, |_| None)
}

/// In a game: turn the shared entities (`{"entity": id}`) and the players (`{"player": id}`) a
/// server's call names into the game's own entities for them: `local` finds a shared entity's,
/// `ped` a player's ped (their own in their own game, the one shown for them in another). A
/// call naming one the game does not have is refused.
pub fn resolve_handles(
    args: &mut [Value],
    local: impl Fn(crate::entity::EntityId) -> Option<u128>,
    ped: impl Fn(u64) -> Option<u128>,
) -> Result<(), String> {
    for arg in args {
        if let Value::Object(fields) = arg
            && fields.len() == 1
            && fields.contains_key("entity")
        {
            let id = shared_entity(arg).ok_or("not a shared entity's id")?;
            let guid =
                local(id).ok_or_else(|| format!("shared entity {id} is not in this game"))?;
            *arg = json!(format!("{guid:032X}"));
        } else if let Value::Object(fields) = arg
            && fields.len() == 1
            && fields.contains_key(PLAYER)
        {
            let id = player_of(arg).ok_or("not a player's id")?;
            let guid = ped(id).ok_or_else(|| format!("player {id} is not in this game"))?;
            *arg = json!(format!("{guid:032X}"));
        }
    }
    Ok(())
}

/// How an API object crosses as an in-game function's argument (at any depth): a shared entity
/// `{"romevi:entity": id}`, a player `{"romevi:player": id}`, and once the game has found it,
/// its handle there `{"romevi:handle": "<32 hex digits>"}` ([`resolve_arguments`]). A
/// script's own table never has these keys: the server refuses one that does.
pub const ARG_ENTITY: &str = "romevi:entity";
pub const ARG_PLAYER: &str = "romevi:player";
pub const ARG_HANDLE: &str = "romevi:handle";
/// How deep into nested tables and lists arguments are resolved.
const MAX_DEPTH: usize = 32;

/// Whether `value` is one of the reserved forms of [`ARG_ENTITY`].
pub fn reserved(fields: &serde_json::Map<String, Value>) -> bool {
    [ARG_ENTITY, ARG_PLAYER, ARG_HANDLE]
        .iter()
        .any(|key| fields.contains_key(*key))
}

/// In a game: the API objects among an in-game function's arguments, at any depth, become this
/// game's handles for them (`{"romevi:handle": …}`), or `null` when the game does not have
/// them.
pub fn resolve_arguments(
    args: &mut [Value],
    local: &impl Fn(crate::entity::EntityId) -> Option<u128>,
    ped: &impl Fn(u64) -> Option<u128>,
) {
    fn one(
        value: &mut Value,
        local: &impl Fn(crate::entity::EntityId) -> Option<u128>,
        ped: &impl Fn(u64) -> Option<u128>,
        depth: usize,
    ) {
        match value {
            Value::Object(fields) if fields.len() == 1 && reserved(fields) => {
                let guid = if let Some(id) = fields.get(ARG_ENTITY) {
                    id.as_u64()
                        .and_then(crate::entity::EntityId::new)
                        .and_then(local)
                } else if let Some(id) = fields.get(ARG_PLAYER) {
                    id.as_u64().and_then(ped)
                } else {
                    // A handle the server had from this game already.
                    return;
                };
                *value = match guid {
                    Some(guid) if guid != 0 => json!({ ARG_HANDLE: format!("{guid:032X}") }),
                    _ => Value::Null,
                };
            }
            Value::Object(fields) if depth < MAX_DEPTH => {
                for item in fields.values_mut() {
                    one(item, local, ped, depth + 1);
                }
            }
            Value::Array(items) if depth < MAX_DEPTH => {
                for item in items {
                    one(item, local, ped, depth + 1);
                }
            }
            _ => {}
        }
    }
    for arg in args {
        one(arg, local, ped, 0);
    }
}
