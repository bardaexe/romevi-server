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
        Param, Runs, Table, When, valid_hostname, valid_variable_name,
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
            when: When::Live,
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
                "2 to 128; the license's plan may allow fewer",
            )],
            when: When::Live,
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
            when: When::Live,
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
            when: When::Console,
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
    *shared
        .public_name
        .write()
        .unwrap_or_else(|e| e.into_inner()) = Some(name.to_owned());
    info!("setting", "the server is called {name} now");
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
    match value.parse::<usize>() {
        Ok(n) if (MIN_SLOTS..=limit).contains(&n) => {
            shared.capacity.store(n, Ordering::Release);
            info!("setting", "player slots are {n} now");
            done(&format!("{n} slots; players already on stay"));
        }
        _ => fail(&format!(
            "slots are {MIN_SLOTS} to {limit} (what the license's plan allows)"
        )),
    }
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

/// Server settings by their server.cfg names, then variables.
pub(super) fn set(shared: &Arc<Hub>, name: Option<&str>, value: &str) {
    let Some(name) = name else {
        return list(shared);
    };
    let value = (!value.is_empty()).then_some(value);
    match (name, value) {
        ("sv_hostname", _) => hostname(shared, value.unwrap_or_default()),
        ("sv_maxclients", _) => slots(shared, value),
        ("voice_radius", _) => voice(shared, value),
        _ if REGISTRY.read_at_start(name) => fail(&format!(
            "{name} is read from server.cfg when the server starts; change it there and restart"
        )),
        (_, None) => match shared
            .convars
            .read()
            .ok()
            .and_then(|v| v.get(name).cloned())
        {
            Some(value) => say(&format!("{name} = {value}")),
            None => fail(&format!("{name} is not set")),
        },
        (_, Some(value)) => variable(shared, name, value),
    }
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
        say(&format!("  {key:<NAME_COLUMN$} {}", shown(&key, &value)));
    }
}

/// `set <name> <value>` for a variable: the settings the registry lists as variables take what
/// they take in server.cfg.
fn variable(shared: &Hub, name: &str, value: &str) {
    if !valid_variable_name(name) {
        fail(&format!(
            "a variable's name is up to {MAX_VARIABLE_NAME} letters, digits, _ - . or :"
        ));
        return;
    }
    if value.len() > MAX_VARIABLE_VALUE || value.chars().any(char::is_control) {
        fail(&format!(
            "a value is up to {MAX_VARIABLE_VALUE} characters on one line"
        ));
        return;
    }
    let mut value = value.trim_matches('"');
    if let Some(setting) = REGISTRY.setting(name).filter(|setting| setting.variable) {
        if let Err(error) = setting.check(value) {
            fail(&error.to_string());
            return;
        }
        value = value.trim();
    }
    if let Ok(mut variables) = shared.convars.write() {
        if variables.len() >= MAX_VARIABLES && !variables.contains_key(name) {
            fail(&format!("at most {MAX_VARIABLES} variables"));
            return;
        }
        variables.insert(name.to_owned(), value.to_owned());
    }
    info!("setting", "variable {name} set");
    debug!("setting", "{name} = {}", shown(name, value));
    done(&format!("{name} = {}", shown(name, value)));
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
        done(&format!("{name} removed"));
    } else {
        fail(&format!("{name} is not set"));
    }
}

/// A variable's value, hidden when its name says it is a secret.
pub(in crate::console) fn shown(name: &str, value: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if ["key", "secret", "token", "password", "connection_string"]
        .iter()
        .any(|w| lower.contains(w))
    {
        "•••••• (hidden)".to_owned()
    } else {
        value.to_owned()
    }
}
