// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What scripts find where they run: the globals of a server script and of an in-game function,
//! and the classes the class helper recorded, as the runtime itself installs them. The API
//! reference (`crates/romevi-api`) is checked against these lists, so a class added without a
//! description, or a description of one that is gone, fails its test. The warning of what an
//! in-game function reads that a game does not have goes by [`in_game`] too.
use crate::{
    runtime::{Game, Runtime},
    sandbox::Sandbox,
};
use mlua::{Lua, Table, Value};
use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::AtomicUsize},
};

/// One name a script sees: a global (`Player`), or a member of a global table
/// (`string.format`).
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

/// A server script for the probe resource: it needs nothing of its own.
pub const PROBE_SCRIPT: &str = "-- What a server script finds before it adds anything.\n";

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

/// Every global of `lua` and the members of its global tables, one level down.
pub(crate) fn list(lua: &Lua) -> mlua::Result<Vec<Global>> {
    let mut list = Vec::new();
    for (name, value) in members(&lua.globals())? {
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
    list(
        &Sandbox::for_game(
            Arc::new(AtomicUsize::new(crate::sandbox::INSTRUCTIONS)),
            false,
        )?
        .lua,
    )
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

    #[test]
    fn each_place_lists_its_own_names() {
        let mut runtime = Runtime::new();
        runtime
            .start(&bundle(
                PROBE,
                &[
                    ("manifest.toml", "scripts = ['main.lua']"),
                    ("main.lua", PROBE_SCRIPT),
                ],
            ))
            .unwrap();
        let server = runtime.surface(PROBE).unwrap().unwrap();
        let has = |list: &[Global], name: &str| list.iter().any(|g| g.name == name);
        for name in [
            "Player",
            "Thread",
            "InGameFunction",
            "Promise",
            "print",
            "require",
        ] {
            assert!(has(&server, name), "{name}");
        }
        for name in ["Citizen", "exports", "source", "json", "promise", "vector3"] {
            assert!(!has(&server, name), "{name}");
        }
        let game = in_game().unwrap();
        for name in ["Native", "Server", "Key", "Nui", "Thread", "print"] {
            assert!(has(&game, name), "{name}");
        }
        for name in ["Report", "IsKeyDown", "Wait", "Citizen", "Player", "json"] {
            assert!(!has(&game, name), "{name}");
        }
        // What the reference describes of the in-game API is there, the classes in files of their
        // own too.
        for name in ["Dui", "Timer", "Json", "Hash", "Vector3", "Resource"] {
            assert!(has(&game, name), "{name}");
        }
        assert!(has(&baseline_server().unwrap(), "string.format"));
        assert!(!has(&baseline_game().unwrap(), "os"));
    }
}
