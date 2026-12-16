// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about settings and variables.
use super::super::paint::{DIM, done, fail, heading, paint, say};
use crate::app::Hub;
use std::sync::{Arc, atomic::Ordering};

/// Settings server.cfg holds that only change with a restart.
pub(crate) const RESTART_SETTINGS: [&str; 4] = [
    "license_key",
    "endpoint_add_tcp",
    "endpoint_add_udp",
    "world_weather",
];

pub(super) fn hostname(shared: &Hub, name: &str) {
    if name.is_empty() {
        say(&shared.name());
        return;
    }
    if name.chars().count() > 64 || name.chars().any(char::is_control) {
        fail("a name is 1 to 64 characters on one line");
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
        Ok(n) if (2..=limit).contains(&n) => {
            shared.capacity.store(n, Ordering::Release);
            info!("setting", "player slots are {n} now");
            done(&format!("{n} slots; players already on stay"));
        }
        _ => fail(&format!(
            "slots are 2 to {limit} (what the license's plan allows)"
        )),
    }
}

pub(super) fn voice(shared: &Hub, value: Option<&str>) {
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
        heading("Settings");
        say(&format!("  {:<16} {}", "sv_hostname", shared.name()));
        say(&format!(
            "  {:<16} {}",
            "sv_maxclients",
            shared.capacity.load(Ordering::Acquire)
        ));
        say(&format!(
            "  {:<16} {}",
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
            say(&format!("  {key:<16} {}", shown(&key, &value)));
        }
        return;
    };
    match (name, value.is_empty()) {
        ("sv_hostname" | "hostname", _) => return hostname(shared, value),
        ("sv_maxclients" | "maxclients", true) => return slots(shared, None),
        ("sv_maxclients" | "maxclients", false) => return slots(shared, Some(value)),
        ("voice_radius", true) => return voice(shared, None),
        ("voice_radius", false) => return voice(shared, Some(value)),
        _ => {}
    }
    if RESTART_SETTINGS.contains(&name) {
        fail(&format!(
            "{name} is read from server.cfg when the server starts; change it there and restart"
        ));
        return;
    }
    if value.is_empty() {
        match shared
            .convars
            .read()
            .ok()
            .and_then(|v| v.get(name).cloned())
        {
            Some(value) => say(&format!("{name} = {value}")),
            None => fail(&format!("{name} is not set")),
        }
        return;
    }
    if !(1..=64).contains(&name.len())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
    {
        fail("a variable's name is up to 64 letters, digits, _ - . or :");
        return;
    }
    if value.len() > 1024 || value.chars().any(char::is_control) {
        fail("a value is up to 1024 characters on one line");
        return;
    }
    let value = value.trim_matches('"');
    // The shared world's settings take what server.cfg takes.
    if let Err(error) = crate::config::check_world_setting(name, value) {
        fail(&error.to_string());
        return;
    }
    let value = if crate::config::WORLD_SETTINGS
        .iter()
        .any(|(w, _)| *w == name)
    {
        value.trim()
    } else {
        value
    };
    if let Ok(mut variables) = shared.convars.write() {
        if variables.len() >= 256 && !variables.contains_key(name) {
            fail("at most 256 variables");
            return;
        }
        variables.insert(name.to_owned(), value.to_owned());
    }
    info!("setting", "variable {name} set");
    debug!("setting", "{name} = {}", shown(name, value));
    done(&format!("{name} = {}", shown(name, value)));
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
