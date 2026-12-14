//! What scripts find where they run: the globals of a server script, an in-game function and a
//! legacy client script, as the runtime itself installs them. The API reference
//! (`crates/romevi-api`) is checked against these lists, so a function added here without a
//! description, or a description of one that is gone, fails its test. Nothing else uses them.
use crate::{
    runtime::{Game, Runtime, Side},
    sandbox::Sandbox,
};
use mlua::{Lua, Table, Value};
use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::AtomicUsize},
};

/// One name a script sees: a global (`SpawnPlayer`), a member of a global table
/// (`Citizen.Wait`, `MySQL.query`), or a method of a handle a function returns
/// (`InGameFunction:run`, `Task:await`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Global {
    pub name: String,
    /// Lua's word for the value: `function`, `table`, `number`...
    pub kind: &'static str,
}

/// One class, group or value type of the API as the runtime's class helper recorded it while a
/// resource loaded (`api/class.lua`). The reference's `[[class]]` entries are checked against
/// these, member by member.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClassRecord {
    pub name: String,
    /// `class`, `group` or `value`.
    pub kind: String,
    pub extends: Option<String>,
    /// Whether scripts find it by its name.
    pub global: bool,
    /// Whether calling the class itself makes something (`Vector3(x, y, z)`).
    pub call: bool,
    pub functions: Vec<String>,
    pub methods: Vec<String>,
    pub properties: Vec<String>,
    /// Each hook's name and whether it asks.
    pub hooks: Vec<(String, bool)>,
}

/// The handles a server script gets back from `InGameFunction` and its runs, by the names
/// the reference gives their classes. The probe resource below makes one of each.
const HANDLES: [(&str, &str); 4] = [
    ("__probe_handle", "InGameFunction"),
    ("__probe_task", "Task"),
    ("__probe_group", "TaskGroup"),
    ("__probe_promise", "Promise"),
];

/// A server script that makes one of each handle, so their methods can be listed.
pub const PROBE_SERVER_SCRIPT: &str = r#"
__probe_handle = InGameFunction(function() end)
__probe_task = __probe_handle:run(1)
__probe_group = __probe_handle:run(-1)
__probe_promise = promise.new()
"#;

/// The name of the resource the lists are taken from.
pub const PROBE: &str = "probe";

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Nil => "nil",
        Value::Boolean(_) => "boolean",
        Value::Integer(_) | Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Table(_) => "table",
        Value::Function(_) => "function",
        Value::Thread(_) => "thread",
        _ => "userdata",
    }
}

fn members(table: &Table) -> mlua::Result<Vec<(String, Value)>> {
    let mut found = Vec::new();
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair?;
        if let Value::String(key) = key {
            found.push((key.to_string_lossy(), value));
        }
    }
    Ok(found)
}

/// Every global of `lua` and the members of its global tables, one level down; the handles of
/// [`HANDLES`] as their classes' methods instead.
pub(crate) fn list(lua: &Lua) -> mlua::Result<Vec<Global>> {
    let mut list = Vec::new();
    for (name, value) in members(&lua.globals())? {
        if let Some((_, class)) = HANDLES.iter().find(|(global, _)| *global == name) {
            // The scripting API's InGameFunction keeps the old `run` (ingame/server.rs).
            let legacy = (*class == "InGameFunction")
                .then(|| {
                    lua.named_registry_value::<Option<Table>>(crate::ingame::server::LEGACY_HANDLE)
                })
                .transpose()?
                .flatten();
            let methods = match (&value, legacy) {
                (_, Some(legacy)) => Some(legacy),
                (Value::Table(handle), None) => handle
                    .metatable()
                    .and_then(|meta| meta.raw_get::<Option<Table>>("__index").ok().flatten()),
                _ => None,
            };
            if let Some(methods) = methods {
                for (method, value) in members(&methods)? {
                    if !method.starts_with("__") {
                        list.push(Global {
                            name: format!("{class}:{method}"),
                            kind: kind(&value),
                        });
                    }
                }
            }
            continue;
        }
        if name == "_G" {
            continue;
        }
        if let Value::Table(table) = &value {
            for (member, value) in members(table)? {
                list.push(Global {
                    name: format!("{name}.{member}"),
                    kind: kind(&value),
                });
            }
        }
        list.push(Global {
            kind: kind(&value),
            name,
        });
    }
    list.sort();
    Ok(list)
}

/// What a bare server sandbox has before ROME VI installs anything: Lua's own library.
pub fn baseline_server() -> mlua::Result<Vec<Global>> {
    list(&Sandbox::new()?.lua)
}

/// What a bare sandbox in a player's game has: Lua's own library, narrower.
pub fn baseline_game() -> mlua::Result<Vec<Global>> {
    list(&Sandbox::for_game(Arc::new(AtomicUsize::new(crate::sandbox::INSTRUCTIONS)))?.lua)
}

/// A game that runs no native: the lists need the natives installed, not run.
struct NoGame;

impl Game for NoGame {
    fn invoke(
        &self,
        _resource: &str,
        _hash: u64,
        _args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        Err("no game".into())
    }
}

/// A resource of these files, as a cache holds it.
pub fn bundle(name: &str, files: &[(&str, &str)]) -> CachedResource {
    let files: BTreeMap<String, Vec<u8>> = files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()))
        .collect();
    CachedResource {
        info: ResourceInfo {
            name: name.into(),
            version_hash: version_hash(&files),
        },
        files,
    }
}

/// What a legacy client script finds in a player's game (`legacy_client_scripts 'yes'`).
/// Natives are found by name when first used, so they are not among these.
pub fn legacy_client() -> mlua::Result<Vec<Global>> {
    let mut runtime = Runtime::new(Side::Client);
    runtime.start(
        &bundle(
            PROBE,
            &[
                (
                    "manifest.lua",
                    "legacy_client_scripts 'yes'\nclient_script 'client.lua'",
                ),
                ("client.lua", ""),
            ],
        ),
        Some(Arc::new(NoGame)),
    )?;
    runtime.surface(PROBE).unwrap_or_else(|| Ok(Vec::new()))
}

/// What an in-game function finds in a player's game. Natives are found by name when first
/// used, so they are not among these.
pub fn in_game() -> mlua::Result<Vec<Global>> {
    crate::ingame::Runner::new(Some(Arc::new(NoGame))).surface(PROBE)
}

/// The classes of the in-game API, as the class helper recorded them in a player's game (5.2).
pub fn in_game_records() -> mlua::Result<Vec<ClassRecord>> {
    crate::ingame::Runner::new(Some(Arc::new(NoGame))).records(PROBE)
}

impl Runtime {
    /// What the scripts of running resource `name` see (none: it is not running).
    pub fn surface(&self, name: &str) -> Option<mlua::Result<Vec<Global>>> {
        self.resources
            .get(name)
            .map(|resource| list(&resource.vm.lua))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // phase 6: delete with the old API (the probes are rewritten for classes then)
    #[test]
    fn each_place_lists_its_own_functions() {
        let mut runtime = Runtime::new(Side::Server);
        runtime
            .start(
                &bundle(
                    PROBE,
                    &[
                        ("manifest.lua", "script 'main.lua'"),
                        ("main.lua", PROBE_SERVER_SCRIPT),
                    ],
                ),
                None,
            )
            .unwrap();
        let server = runtime.surface(PROBE).unwrap().unwrap();
        let has = |list: &[Global], name: &str| list.iter().any(|g| g.name == name);
        for name in [
            "SpawnPlayer",
            "Citizen.Wait",
            "InGameFunction:run",
            "Task:await",
            "TaskGroup:cancel",
            "Promise:next",
            "PerformHttpRequest",
            "GetPlayerIdentifier",
        ] {
            assert!(has(&server, name), "{name}");
        }
        assert!(!has(&server, "__probe_task"));
        let game = in_game().unwrap();
        assert!(has(&game, "Report") && has(&game, "IsKeyDown") && !has(&game, "SpawnPlayer"));
        let legacy = legacy_client().unwrap();
        assert!(has(&legacy, "TriggerServerEvent") && has(&legacy, "Citizen.InvokeNative"));
        assert!(has(&baseline_server().unwrap(), "string.format"));
        assert!(!has(&baseline_game().unwrap(), "os"));
    }
}
