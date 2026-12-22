// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's ROME VI profile, as they choose to share it: `player:GetProfile(fields)`
//! (`api/profile.lua`), a promise of `{ shared, refused }`.
//!
//! The values come from the portal, never from the player's PC. The server asks it with its
//! license; the portal answers from the player's own decisions for this server, field by field,
//! and asks the player (in the launcher and in the game) about a field they have not decided yet.
//! The answer comes once, within about two and a half minutes: a player who does not answer in
//! two refuses what they had not decided. The promise rejects only when the portal could not be
//! reached ([`Runtime::profile_unreachable`]).

use crate::runtime::{Outbound, Resource, Runtime};
use mlua::{Function, Value};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// The fields a script may ask for, in the order answers list them. `screenshots` is a
/// permission, not a value: shared, it is `''`, and `player:TakePhoto` may take photos.
pub const FIELDS: [&str; 6] = [
    "avatar",
    "username",
    "nickname",
    "email",
    "about",
    "screenshots",
];
/// How long a call may wait before it is answered with everything refused: the player's two
/// minutes, and the server's last look at the portal.
pub(crate) const PATIENCE: Duration = Duration::from_secs(150);
/// The most calls one resource waits on at a time.
const WAITING: usize = 512;

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A call a script waits on.
pub(crate) struct Asking {
    pub player: u64,
    pub handler: Function,
    pub fields: Vec<&'static str>,
    pub due: Duration,
}

/// The primitives of `player:GetProfile` (`api/profile.lua`): `profileFields`, the field names,
/// and `profile(player, fields, handler)`, which asks for `fields` (names of `profileFields`,
/// each once) of player `player`'s profile. `handler` gets `(true, shared, refused)`, or
/// `(false, why)` when the portal could not be reached.
pub(crate) fn primitives(resource: &Resource, primitives: &mlua::Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    primitives.set("profileFields", FIELDS)?;
    let owner: String = primitives.get("name")?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "profile",
        lua.create_function(
            move |_, (player, given, handler): (u64, Vec<String>, Function)| {
                let fields: Vec<&'static str> = FIELDS
                    .into_iter()
                    .filter(|f| given.iter().any(|n| n == f))
                    .collect();
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.profiles.len() >= WAITING {
                    return Ok(Some(format!(
                        "a resource waits for at most {WAITING} profiles at once"
                    )));
                }
                if state.outgoing.len() >= crate::runtime::RESOURCE_QUEUE {
                    return Ok(Some(
                        "too much waits to go out; ask less at once".to_owned(),
                    ));
                }
                let id = NEXT.fetch_add(1, Ordering::Relaxed);
                let due = state.now.saturating_add(PATIENCE);
                state.profiles.insert(
                    id,
                    Asking {
                        player,
                        handler,
                        fields: fields.clone(),
                        due,
                    },
                );
                state.outgoing.push_back(Outbound::Profile {
                    player,
                    id,
                    fields: fields.iter().map(|f| (*f).to_owned()).collect(),
                    resource: owner.clone(),
                });
                Ok(None)
            },
        )?,
    )
}

impl Runtime {
    /// The portal could not be reached for call `id` of `player`: `player:GetProfile`'s promise
    /// rejects with `why`. Returns whether a script was waiting for it.
    pub fn profile_unreachable(&mut self, player: u64, id: u64, why: &str) -> bool {
        let found = self.resources.iter().find_map(|(name, resource)| {
            let mut state = resource.state.lock().ok()?;
            if state.profiles.get(&id)?.player != player {
                return None;
            }
            state
                .profiles
                .remove(&id)
                .map(|asking| (name.clone(), asking))
        });
        let Some((name, asking)) = found else {
            return false;
        };
        {
            let Some(resource) = self.resources.get(&name) else {
                return true;
            };
            let lua = &resource.vm.lua;
            let result = (|| {
                let thread = lua.create_thread(asking.handler)?;
                resource.vm.resume(
                    &thread,
                    mlua::MultiValue::from_vec(vec![
                        Value::Boolean(false),
                        Value::String(lua.create_string(why)?),
                    ]),
                )?;
                Ok::<(), mlua::Error>(())
            })();
            if let Err(error) = result {
                self.record(crate::failure::in_handler(
                    &name,
                    "player:GetProfile",
                    &error,
                ));
            }
        }
        true
    }

    /// The answer to call `id` for `player`: the shared fields' values (`profile`); every other
    /// field asked for is refused. Returns whether a script was waiting for it.
    pub fn profile_result(
        &mut self,
        player: u64,
        id: u64,
        profile: &serde_json::Map<String, serde_json::Value>,
    ) -> bool {
        let found = self.resources.iter().find_map(|(name, resource)| {
            let mut state = resource.state.lock().ok()?;
            if state.profiles.get(&id)?.player != player {
                return None;
            }
            state
                .profiles
                .remove(&id)
                .map(|asking| (name.clone(), asking))
        });
        let Some((name, asking)) = found else {
            return false;
        };
        self.answer_profile(&name, asking, profile);
        true
    }

    /// Answer the calls nobody answered in time: everything refused.
    pub(crate) fn expire_profiles(&mut self, now: Duration) {
        let mut late = Vec::new();
        for (name, resource) in &self.resources {
            let Ok(mut state) = resource.state.lock() else {
                continue;
            };
            let ids: Vec<u64> = state
                .profiles
                .iter()
                .filter(|(_, asking)| asking.due <= now)
                .map(|(id, _)| *id)
                .collect();
            for id in ids {
                if let Some(asking) = state.profiles.remove(&id) {
                    late.push((name.clone(), asking));
                }
            }
        }
        for (name, asking) in late {
            self.answer_profile(&name, asking, &serde_json::Map::new());
        }
    }

    fn answer_profile(
        &mut self,
        name: &str,
        asking: Asking,
        profile: &serde_json::Map<String, serde_json::Value>,
    ) {
        let Some(resource) = self.resources.get(name) else {
            return;
        };
        let lua = &resource.vm.lua;
        let result = (|| {
            let shared = lua.create_table()?;
            let refused = lua.create_table()?;
            for field in &asking.fields {
                match profile.get(*field).and_then(serde_json::Value::as_str) {
                    Some(value) => shared.set(*field, value)?,
                    None => refused.push(*field)?,
                }
            }
            let thread = lua.create_thread(asking.handler)?;
            resource.vm.resume(
                &thread,
                mlua::MultiValue::from_vec(vec![
                    Value::Boolean(true),
                    Value::Table(shared),
                    Value::Table(refused),
                ]),
            )?;
            Ok::<(), mlua::Error>(())
        })();
        if let Err(error) = result {
            self.record(crate::failure::in_handler(
                name,
                "player:GetProfile",
                &error,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Outbound, Runtime};
    use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
    use serde_json::json;
    use std::{collections::BTreeMap, time::Duration};

    fn started(script: &str) -> Runtime {
        let files = BTreeMap::from([
            ("manifest.lua".to_owned(), b"script 'main.lua'".to_vec()),
            ("main.lua".to_owned(), script.as_bytes().to_vec()),
        ]);
        let bundle = CachedResource {
            info: ResourceInfo {
                name: "profiles".into(),
                version_hash: version_hash(&files),
            },
            files,
        };
        let mut runtime = Runtime::new();
        runtime.start(&bundle).unwrap();
        runtime
    }

    /// Player `id` is here, for the running resources' `Player.Get`; then the console runs `go`.
    fn go(runtime: &mut Runtime, id: u64) {
        runtime.set_players(&[crate::ScriptPlayer {
            id,
            name: format!("p{id}"),
            identifier: None,
            coords: None,
            dead: None,
            admin: false,
            account: None,
            health: None,
        }]);
        runtime.command(0, "go", true).unwrap();
    }

    /// What the runtime sent out: the profile calls (player, id, fields, resource), and what
    /// the scripts printed.
    #[allow(clippy::type_complexity)]
    fn drained(runtime: &mut Runtime) -> (Vec<(u64, u64, Vec<String>, String)>, Vec<String>) {
        let (mut calls, mut printed) = (Vec::new(), Vec::new());
        for out in runtime.drain() {
            match out {
                Outbound::Profile {
                    player,
                    id,
                    fields,
                    resource,
                } => calls.push((player, id, fields, resource)),
                Outbound::Log { message, .. } => printed.push(message),
                _ => {}
            }
        }
        (calls, printed)
    }

    #[test]
    fn a_call_names_its_player_and_fields_and_gets_what_is_shared() {
        let mut runtime = started(
            r#"
            Command.Register('go', function()
                local player = Player.Get(3)
                local profile = player:GetProfile({ 'email', 'nickname', 'avatar', 'nickname' }):Await()
                local shared, refused = profile.shared, profile.refused
                print(('%s|%s|%s|%d|%s|%s'):format(tostring(player.Id), tostring(shared.nickname),
                    tostring(shared.avatar), #refused, table.concat(refused, ','), tostring(shared.username)))
            end)
            "#,
        );
        go(&mut runtime, 3);
        let (calls, _) = drained(&mut runtime);
        assert_eq!(calls.len(), 1);
        let (player, id, fields, resource) = calls[0].clone();
        assert_eq!((player, resource.as_str()), (3, "profiles"));
        assert_eq!(fields, ["avatar", "nickname", "email"]);
        // Another player's answer, or another call's, reaches nobody.
        let profile = json!({ "nickname": "Leaf", "avatar": "https://portal.example/a.png", "username": "extra" });
        let profile = profile.as_object().unwrap();
        assert!(!runtime.profile_result(4, id, profile));
        assert!(!runtime.profile_result(3, id + 1000, profile));
        assert!(runtime.profile_result(3, id, profile));
        runtime.tick(Duration::from_millis(10), Duration::from_millis(5));
        // Only the fields asked for; the rest refused, in order.
        assert_eq!(
            drained(&mut runtime).1,
            ["3|Leaf|https://portal.example/a.png|1|email|nil"]
        );
        assert!(!runtime.profile_result(3, id, profile), "answered once");
    }

    #[test]
    fn an_unanswered_call_refuses_everything_in_time() {
        let mut runtime = started(
            r#"
            Command.Register('go', function()
                local profile = Player.Get(5):GetProfile('about'):Await()
                print(tostring(next(profile.shared)) .. '|' .. table.concat(profile.refused, ','))
            end)
            "#,
        );
        go(&mut runtime, 5);
        assert_eq!(drained(&mut runtime).0.len(), 1);
        runtime.tick(
            super::PATIENCE - Duration::from_secs(1),
            Duration::from_millis(5),
        );
        assert!(drained(&mut runtime).1.is_empty());
        runtime.tick(super::PATIENCE, Duration::from_millis(5));
        runtime.tick(
            super::PATIENCE + Duration::from_millis(10),
            Duration::from_millis(5),
        );
        assert_eq!(drained(&mut runtime).1, ["nil|about"]);
    }
}
