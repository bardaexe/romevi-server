//! A player's ROME VI profile, as they choose to share it: `GetPlayerProfile(player, fields,
//! function(profile, refused) end)`.
//!
//! The values come from the portal, never from the player's PC. The server asks it with its
//! license; the portal answers from the player's own decisions for this server, field by field,
//! and asks the player (in the launcher and in the game) about a field they have not decided yet.
//! The callback gets `profile`, the fields the player shares with their values, and `refused`,
//! the other fields asked for. It is called once, within about two and a half minutes: a player
//! who does not answer in two refuses what they had not decided.
//!
//! An unknown field is an error in the script; everything else (no portal, a player without a
//! ROME VI account, an old launcher) is an answer with the fields refused.
//!
//! The callback form is the one a promise wraps (`promise.new`, `Citizen.Await`): a call
//! without a callback will return one where promises exist.
//!
//! The new API's `player:GetProfile(fields)` (`api/profile.lua`) asks through the same queue
//! ([`primitives`]) and gets a promise: of `{ shared, refused }`, rejected only when the portal
//! could not be reached ([`Runtime::profile_unreachable`]).

use crate::runtime::{Outbound, Resource, Runtime};
use mlua::{Function, Value};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// The fields a script may ask for, in the order answers list them.
pub const FIELDS: [&str; 5] = ["avatar", "username", "nickname", "email", "about"];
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
    /// `player:GetProfile`: the handler is `handler(true, shared, refused)`, or
    /// `handler(false, why)` when the portal could not be reached; it runs without `source`.
    pub modern: bool,
}

/// The fields named by `given` (a list of names, or one name), each once, in [`FIELDS`] order.
fn fields(given: &Value) -> mlua::Result<Vec<&'static str>> {
    let mut names = Vec::new();
    match given {
        Value::String(name) => names.push(name.to_str()?.to_owned()),
        Value::Table(list) => {
            for value in list.clone().sequence_values::<Value>() {
                match value? {
                    Value::String(name) => names.push(name.to_str()?.to_owned()),
                    other => {
                        return Err(mlua::Error::runtime(format!(
                            "GetPlayerProfile: a field is a name, not a {}",
                            other.type_name()
                        )));
                    }
                }
            }
        }
        other => {
            return Err(mlua::Error::runtime(format!(
                "GetPlayerProfile(player, fields, callback): fields is a list of names, not a {}",
                other.type_name()
            )));
        }
    }
    if let Some(unknown) = names.iter().find(|n| !FIELDS.contains(&n.as_str())) {
        return Err(mlua::Error::runtime(format!(
            "GetPlayerProfile: `{unknown}` is not a profile field (avatar, username, nickname, email, about)"
        )));
    }
    if names.is_empty() {
        return Err(mlua::Error::runtime(
            "GetPlayerProfile: ask for one or more of avatar, username, nickname, email, about",
        ));
    }
    Ok(FIELDS
        .into_iter()
        .filter(|f| names.iter().any(|n| n == f))
        .collect())
}

pub(crate) fn install(resource: &Resource, name: &str) -> mlua::Result<()> {
    let owner = name.to_owned();
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    lua.globals().set(
        "GetPlayerProfile",
        lua.create_function(
            move |_, (player, given, handler): (Value, Value, Value)| {
                let player = match player {
                    Value::Integer(id) if id > 0 => id as u64,
                    Value::Number(id) if id > 0.0 && id.fract() == 0.0 => id as u64,
                    Value::String(ref text) => text
                        .to_str()?
                        .trim()
                        .parse::<u64>()
                        .ok()
                        .filter(|id| *id > 0)
                        .ok_or_else(|| {
                            mlua::Error::runtime("GetPlayerProfile: the first argument is a player's id")
                        })?,
                    _ => {
                        return Err(mlua::Error::runtime(
                            "GetPlayerProfile: the first argument is a player's id",
                        ));
                    }
                };
                let fields = fields(&given)?;
                let Value::Function(handler) = handler else {
                    return Err(mlua::Error::runtime(
                        "GetPlayerProfile(player, fields, function(profile, refused) end): the answer comes to a function",
                    ));
                };
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.profiles.len() >= WAITING {
                    return Err(mlua::Error::runtime(
                        "GetPlayerProfile: too many calls are waiting for an answer",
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
                        modern: false,
                    },
                );
                state.outgoing.push_back(Outbound::Profile {
                    player,
                    id,
                    fields: fields.iter().map(|f| (*f).to_owned()).collect(),
                    resource: owner.clone(),
                });
                Ok(())
            },
        )?,
    )
}

/// The primitives of `player:GetProfile` (`api/profile.lua`): `profileFields`, the field names,
/// and `profile(player, fields, handler)`, which asks for `fields` (names of `profileFields`,
/// each once) of player `player`'s profile; `handler` gets the answer (see [`Asking::modern`]).
pub(crate) fn primitives(resource: &Resource, p: &mlua::Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    p.set("profileFields", FIELDS)?;
    let owner: String = p.get("name")?;
    let state = Arc::clone(&resource.state);
    p.set(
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
                if state.outgoing.len() >= 256 {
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
                        modern: true,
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
    /// rejects with `why`; `GetPlayerProfile`'s callback gets every field refused, as before.
    /// Returns whether a script was waiting for it.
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
        if asking.modern {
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
        } else {
            self.answer_profile(&name, asking, &serde_json::Map::new());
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
        let modern = asking.modern;
        let result = (|| {
            let shared = lua.create_table()?;
            let refused = lua.create_table()?;
            for field in &asking.fields {
                match profile.get(*field).and_then(serde_json::Value::as_str) {
                    Some(value) => shared.set(*field, value)?,
                    None => refused.push(*field)?,
                }
            }
            if modern {
                let thread = lua.create_thread(asking.handler)?;
                resource.vm.resume(
                    &thread,
                    mlua::MultiValue::from_vec(vec![
                        Value::Boolean(true),
                        Value::Table(shared),
                        Value::Table(refused),
                    ]),
                )?;
                return Ok(());
            }
            lua.globals().set("source", asking.player)?;
            let thread = lua.create_thread(asking.handler)?;
            resource.vm.resume(
                &thread,
                mlua::MultiValue::from_vec(vec![Value::Table(shared), Value::Table(refused)]),
            )?;
            if thread.status() == mlua::ThreadStatus::Resumable {
                return Err(mlua::Error::runtime(
                    "GetPlayerProfile's callback must schedule Wait in CreateThread",
                ));
            }
            Ok(())
        })();
        let reset = lua.globals().set("source", 0);
        if let Err(error) = result.and(reset) {
            let what = if modern {
                "player:GetProfile"
            } else {
                "GetPlayerProfile"
            };
            self.record(crate::failure::in_handler(name, what, &error));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Outbound, Runtime, Side};
    use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
    use serde_json::json;
    use std::{collections::BTreeMap, time::Duration};

    fn started(script: &str) -> Runtime {
        let files = BTreeMap::from([
            ("manifest.lua".into(), b"script 'main.lua'".to_vec()),
            ("main.lua".into(), script.as_bytes().to_vec()),
        ]);
        let mut runtime = Runtime::new(Side::Server);
        runtime
            .start(
                &CachedResource {
                    info: ResourceInfo {
                        name: "profiles".into(),
                        version_hash: version_hash(&files),
                    },
                    files,
                },
                None,
            )
            .unwrap();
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

    // phase 6: delete with the old API (player:GetProfile's mistakes are tested in tests/web.rs)
    #[test]
    fn mistakes_are_errors_in_the_script() {
        for (call, error) in [
            (
                "GetPlayerProfile(1, { 'password' }, function() end)",
                "`password` is not a profile field",
            ),
            ("GetPlayerProfile(1, {}, function() end)", "one or more of"),
            (
                "GetPlayerProfile(1, { 3 }, function() end)",
                "a field is a name",
            ),
            (
                "GetPlayerProfile(0, { 'email' }, function() end)",
                "a player's id",
            ),
            (
                "GetPlayerProfile(1, { 'email' })",
                "the answer comes to a function",
            ),
        ] {
            let mut runtime = Runtime::new(Side::Server);
            let files = BTreeMap::from([
                ("manifest.lua".into(), b"script 'main.lua'".to_vec()),
                ("main.lua".into(), call.as_bytes().to_vec()),
            ]);
            let failed = runtime.start(
                &CachedResource {
                    info: ResourceInfo {
                        name: "profiles".into(),
                        version_hash: version_hash(&files),
                    },
                    files,
                },
                None,
            );
            let message = failed
                .map(|_| String::new())
                .unwrap_or_else(|e| e.to_string());
            assert!(message.contains(error), "{call}: {message}");
        }
    }
}
