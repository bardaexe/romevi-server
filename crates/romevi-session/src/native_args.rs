// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The entity, player and handle markers in a native's arguments and an in-game function's
//! arguments, and how a game turns them into its own handles.

use serde_json::{Value, json};

/// A shared entity named by the server's id: the number itself, or `{"entity": id}`.
pub fn shared_entity(value: &Value) -> Option<crate::entity::EntityId> {
    let number = match value {
        Value::Object(fields) if fields.len() == 1 => fields.get("entity")?.as_u64()?,
        Value::Number(number) => number.as_u64()?,
        _ => return None,
    };
    crate::entity::EntityId::new(number)
}

/// A player named by the server's id, standing for their ped (`{"player": id}`).
pub fn player_of(value: &Value) -> Option<u64> {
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

/// In a game: turn the shared entities a server's call names (`{"entity": id}`, as `romevi_natives::prepare`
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
/// `ped` a player's ped (their own in their own game, the one shown for them in another). They
/// are found as arguments, as a GUID argument's value (`{"guid": …}`), and as the values of a
/// struct's entity fields (`{"struct": {"set": [[offset, "entity", …], …]}}`). A call naming one
/// the game does not have is refused.
pub fn resolve_handles(
    args: &mut [Value],
    local: impl Fn(crate::entity::EntityId) -> Option<u128>,
    ped: impl Fn(u64) -> Option<u128>,
) -> Result<(), String> {
    for arg in args {
        resolve_one(arg, &local, &ped)?;
        let Value::Object(fields) = arg else {
            continue;
        };
        if fields.len() != 1 {
            continue;
        }
        if let Some(guid) = fields.get_mut(GUID) {
            resolve_one(guid, &local, &ped)?;
        } else if let Some(Value::Array(set)) =
            fields.get_mut(STRUCT).and_then(|spec| spec.get_mut("set"))
        {
            for field in set {
                if let Some([_, kind, value]) = field.as_array_mut().map(Vec::as_mut_slice)
                    && kind == ENTITY_FIELD
                {
                    resolve_one(value, &local, &ped)?;
                }
            }
        }
    }
    Ok(())
}

/// The wire's keys of a GUID argument and a struct argument, and a struct's entity field kind
/// (`romevi_natives` writes them).
const GUID: &str = "guid";
const STRUCT: &str = "struct";
const ENTITY_FIELD: &str = "entity";

/// One `{"entity": id}` or `{"player": id}` turned into the game's entity for it, in place.
fn resolve_one(
    value: &mut Value,
    local: &impl Fn(crate::entity::EntityId) -> Option<u128>,
    ped: &impl Fn(u64) -> Option<u128>,
) -> Result<(), String> {
    let Value::Object(fields) = value else {
        return Ok(());
    };
    if fields.len() != 1 {
        return Ok(());
    }
    if fields.contains_key("entity") {
        let id = shared_entity(value).ok_or("not a shared entity's id")?;
        let guid = local(id).ok_or_else(|| format!("shared entity {id} is not in this game"))?;
        *value = json!(format!("{guid:032X}"));
    } else if fields.contains_key(PLAYER) {
        let id = player_of(value).ok_or("not a player's id")?;
        let guid = ped(id).ok_or_else(|| format!("player {id} is not in this game"))?;
        *value = json!(format!("{guid:032X}"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entities_inside_a_guid_and_a_struct_are_resolved() {
        let id = u64::from(crate::entity::ENTITY_BASE) + 7;
        let local =
            |entity: crate::entity::EntityId| (u64::from(entity.get()) == id).then_some(0xA1);
        let ped = |player: u64| (player == 4).then_some(0xB2_u128);
        let mut args = vec![
            json!({ "guid": { "player": 4 } }),
            json!({ "struct": { "size": 32, "set": [
                [8, "entity", { "entity": id }],
                [24, "int", { "player": 4 }],
                [0, "entity", "000000000000000000000000000000CD"],
            ] } }),
        ];
        resolve_handles(&mut args, local, ped).unwrap();
        assert_eq!(args[0], json!({ "guid": format!("{:032X}", 0xB2) }));
        let set = &args[1]["struct"]["set"];
        assert_eq!(set[0][2], json!(format!("{:032X}", 0xA1)));
        // Only entity fields are entities.
        assert_eq!(set[1][2], json!({ "player": 4 }));
        assert_eq!(set[2][2], json!("000000000000000000000000000000CD"));
    }

    #[test]
    fn an_entity_the_game_lacks_refuses_the_call() {
        let mut guid = vec![json!({ "guid": { "player": 5 } })];
        assert_eq!(
            resolve_handles(&mut guid, |_| None, |_| None).unwrap_err(),
            "player 5 is not in this game"
        );
        let id = u64::from(crate::entity::ENTITY_BASE) + 9;
        let mut field =
            vec![json!({ "struct": { "size": 16, "set": [[0, "entity", { "entity": id }]] } })];
        assert!(
            resolve_handles(&mut field, |_| None, |_| None)
                .unwrap_err()
                .contains("is not in this game")
        );
    }
}
