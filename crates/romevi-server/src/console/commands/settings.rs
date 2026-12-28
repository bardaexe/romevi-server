// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about settings and variables.
use super::{
    super::paint::{DIM, done, fail, heading, paint, say},
    REGISTRY,
};
use crate::{
    app::Hub,
    config::{
        Command, MAX_HOSTNAME, MAX_VARIABLE_NAME, MAX_VARIABLE_VALUE, MAX_VARIABLES, MIN_SLOTS,
        Param, Runs, Table, retired_setting, valid_hostname, valid_variable_name,
        valid_variable_value,
    },
};
use romevi_script::ParamKind;
use std::sync::{Arc, atomic::Ordering};

/// Where `help` lists these.
const GROUP: &str = "Settings";
/// The width of the name column when `set` lists the settings.
const NAME_COLUMN: usize = 16;

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "sv_hostname",
            aliases: &[],
            group: GROUP,
            help: "The server's name, or change it",
            params: &[Param::new(
                "name",
                ParamKind::Text,
                true,
                "The new name (up to 64 characters)",
            )],
            runs: Runs::Here,
        },
        Command {
            name: "sv_maxclients",
            aliases: &[],
            group: GROUP,
            help: "Player slots, or change them",
            params: &[Param::new(
                "slots",
                ParamKind::Integer,
                true,
                "1 to 2048; the portal's lease may lower it",
            )],
            runs: Runs::Here,
        },
        Command {
            name: "set",
            aliases: &["setr", "sets"],
            group: GROUP,
            help: "List variables and settings, show one, or set it",
            params: &[
                Param::new(
                    "variable",
                    ParamKind::String,
                    true,
                    "A setting or a variable resources read with Server.GetSetting",
                ),
                Param::new("value", ParamKind::Text, true, "The new value"),
            ],
            runs: Runs::Here,
        },
        Command {
            name: "unset",
            aliases: &[],
            group: GROUP,
            help: "Remove a variable",
            params: &[Param::new(
                "variable",
                ParamKind::String,
                false,
                "A variable set before",
            )],
            runs: Runs::Here,
        },
    ],
};

pub(super) fn hostname(shared: &Hub, name: &str) {
    if name.is_empty() {
        say(&shared.name());
        return;
    }
    if !valid_hostname(name) {
        fail(&format!(
            "a name is 1 to {MAX_HOSTNAME} characters on one line"
        ));
        return;
    }
    shared.rename(name.to_owned());
    done("players see the new name; the portal's list shows the name set in Manage servers");
}

pub(super) fn slots(shared: &Hub, value: Option<&str>) {
    let limit = shared.slot_limit.load(Ordering::Acquire);
    let Some(value) = value else {
        say(&format!(
            "{} slots (the license allows {limit})",
            shared.capacity.load(Ordering::Acquire)
        ));
        return;
    };
    // Not a number: as wrong as one out of range.
    let slots = value.parse::<usize>().unwrap_or(0);
    match set_slots(shared, slots) {
        Ok(_) => done(&format!("{slots} slots; players already on stay")),
        Err(why) => fail(&why),
    }
}

/// Gives the server `slots` player slots, within what its license allows; whether that changed
/// them.
pub(super) fn set_slots(shared: &Hub, slots: usize) -> Result<bool, String> {
    let limit = shared.slot_limit.load(Ordering::Acquire);
    if !(MIN_SLOTS..=limit).contains(&slots) {
        return Err(format!("slots are {MIN_SLOTS} to {limit}"));
    }
    let changed = shared.capacity.swap(slots, Ordering::AcqRel) != slots;
    if changed {
        shared.follow_slots(slots);
        info!("setting", "player slots are {slots} now");
    }
    Ok(changed)
}

/// `set voice_radius`: how far voices carry, or change it.
fn voice(shared: &Hub, value: Option<&str>) {
    let Some(value) = value else {
        say(&shared
            .voice_radius()
            .map_or("Voice is off.".to_owned(), |r| {
                format!("Voices carry {r} m.")
            }));
        return;
    };
    match value
        .parse::<f32>()
        .map_err(|_| anyhow::anyhow!("the voice radius is 1 to 100 metres"))
        .and_then(|r| shared.set_voice_radius(r).map(|()| r))
    {
        Ok(radius) => {
            info!("setting", "voices carry {radius} m now");
            done(&format!("voices carry {radius} m"));
        }
        Err(error) => fail(&error.to_string()),
    }
}

/// Settings by their console names, then variables.
pub(super) fn set(shared: &Arc<Hub>, name: Option<&str>, value: &str) {
    let Some(name) = name else {
        return list(shared);
    };
    let value = (!value.is_empty()).then_some(value);
    if let Some(how) = REGISTRY.only_at_start(name) {
        return fail(&how);
    }
    if let Some(says) = retired_setting(name) {
        warn!("setting", "{name}: {says}");
        return;
    }
    match (name, value) {
        ("sv_hostname", _) => hostname(shared, value.unwrap_or_default()),
        ("sv_maxclients", _) => slots(shared, value),
        ("voice_radius", _) => voice(shared, value),
        ("verbosity", _) => super::server::set_verbosity(value),
        (_, None) => show(shared, name),
        (_, Some(value)) => variable(shared, name, value),
    }
}

/// `set <name>`: what a variable or setting is.
fn show(shared: &Hub, name: &str) {
    let set = shared
        .convars
        .read()
        .ok()
        .and_then(|variables| variables.get(name).cloned());
    match set {
        Some(value) => say(&format!("{name} = {}", shown(shared, name, &value))),
        None => match following(shared, name) {
            Some(follows) => say(&follows),
            None => fail(&format!("{name} is not set")),
        },
    }
}

/// What a setting that follows another while it is not set says then: which one, and what that
/// comes to now.
fn following(shared: &Hub, name: &str) -> Option<String> {
    let (leader, on) = shared.followed(name)?;
    let now = if on { "on" } else { "off" };
    Some(format!("{name} is not set: it follows {leader} ({now})"))
}

/// `set` alone: the server's settings, then the variables.
fn list(shared: &Hub) {
    heading("Settings");
    say(&format!(
        "  {:<NAME_COLUMN$} {}",
        "sv_hostname",
        shared.name()
    ));
    say(&format!(
        "  {:<NAME_COLUMN$} {}",
        "sv_maxclients",
        shared.capacity.load(Ordering::Acquire)
    ));
    say(&format!(
        "  {:<NAME_COLUMN$} {}",
        "voice_radius",
        shared
            .voice_radius()
            .map_or("off".into(), |r| r.to_string())
    ));
    let variables = shared.convars.read().map(|v| v.clone()).unwrap_or_default();
    heading("Variables");
    if variables.is_empty() {
        say(&paint(
            DIM,
            "  None. set <name> <value> adds one; resources read it with Server.GetSetting.",
        ));
    }
    for (key, value) in variables {
        say(&format!(
            "  {key:<NAME_COLUMN$} {}",
            shown(shared, &key, &value)
        ));
    }
}

/// `set <name> <value>` for a variable or a setting kept with them.
fn variable(shared: &Hub, name: &str, value: &str) {
    let value = value.trim_matches('"');
    match put_variable(shared, name, value) {
        Ok(_) => done(&format!("{name} = {}", shown(shared, name, value))),
        Err(why) => fail(&why),
    }
}

/// Sets variable or setting `name` to `value`: a setting takes what it takes in server.toml.
/// Whether that changed it; or why the value is not one.
pub(super) fn put_variable(shared: &Hub, name: &str, value: &str) -> Result<bool, String> {
    if !valid_variable_name(name) {
        return Err(format!(
            "a variable's name is up to {MAX_VARIABLE_NAME} letters, digits, _ - . or :"
        ));
    }
    let mut value = value;
    if let Some(setting) = REGISTRY.setting(name) {
        setting.check(value).map_err(|error| error.to_string())?;
        value = value.trim();
    } else if !valid_variable_value(value) {
        return Err(format!(
            "a value is up to {MAX_VARIABLE_VALUE} characters on one line"
        ));
    }
    let mut variables = shared.convars.write().unwrap_or_else(|e| e.into_inner());
    if variables.get(name).is_some_and(|known| known == value) {
        return Ok(false);
    }
    if variables.len() >= MAX_VARIABLES && !variables.contains_key(name) {
        return Err(format!("at most {MAX_VARIABLES} variables"));
    }
    variables.insert(name.to_owned(), value.to_owned());
    drop(variables);
    info!("setting", "variable {name} set");
    debug!("setting", "{name} = {}", shown(shared, name, value));
    Ok(true)
}

/// What `set` completes: the server's settings, the world's, then the other variables set, each
/// with what it is.
pub(in crate::console) fn setting_names(
    shared: &Hub,
) -> Vec<(String, Option<String>, Option<String>)> {
    let mut list: Vec<_> = [
        ("sv_hostname", "the server's name"),
        ("sv_maxclients", "player slots"),
        ("voice_radius", "how far voices carry"),
    ]
    .iter()
    .map(|(k, help)| ((*k).to_owned(), None, Some((*help).to_owned())))
    .collect();
    let world = || REGISTRY.settings().filter(|setting| setting.variable);
    list.extend(world().map(|setting| {
        (
            setting.name.to_owned(),
            None,
            Some("world setting".to_owned()),
        )
    }));
    if let Ok(variables) = shared.convars.read() {
        list.extend(
            variables
                .keys()
                .filter(|k| world().all(|setting| setting.name != k.as_str()))
                .map(|k| (k.clone(), None, Some("variable".to_owned()))),
        );
    }
    list
}

pub(super) fn unset(shared: &Hub, name: &str) {
    let removed = shared
        .convars
        .write()
        .is_ok_and(|mut v| v.remove(name).is_some());
    if removed {
        info!("setting", "variable {name} removed");
        done(&following(shared, name).unwrap_or_else(|| format!("{name} removed")));
    } else {
        fail(&format!("{name} is not set"));
    }
}

/// The words that say a variable's value is a secret.
const SECRET_WORDS: [&str; 5] = ["key", "secret", "token", "password", "connection_string"];

/// A variable's value, hidden when its name says it is a secret or it is from secrets.toml.
pub(in crate::console) fn shown(shared: &Hub, name: &str, value: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if SECRET_WORDS.iter().any(|word| lower.contains(word)) || shared.keeps_secret(name) {
        "•••••• (hidden)".to_owned()
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_that_is_gone_is_said_and_kept_nowhere() {
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        for name in ["stamina", "story_door_locks", "character_wheel"] {
            assert!(retired_setting(name).is_some());
            set(&server.shared, Some(name), "on");
            assert!(server.shared.convars.read().unwrap().get(name).is_none());
        }
        assert_eq!(retired_setting("health_hud"), None);
    }

    #[test]
    fn a_setting_that_follows_another_says_so_until_it_is_set() {
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        let hub = &server.shared;
        let safes = || following(hub, "safe_loot");
        let says = |now: &str| {
            Some(format!(
                "safe_loot is not set: it follows world_loot ({now})"
            ))
        };
        assert_eq!(safes(), says("on"));
        put_variable(hub, "world_loot", "off").unwrap();
        assert_eq!(safes(), says("off"));
        assert!(put_variable(hub, "safe_loot", "on").unwrap());
        unset(hub, "safe_loot");
        assert_eq!(safes(), says("off"));
        assert_eq!(following(hub, "world_loot"), None);
        assert_eq!(following(hub, "greeting"), None);
    }
}
