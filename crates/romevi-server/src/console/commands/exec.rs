// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `exec <file.toml>`: a configuration file applied to the running server. What counts at once
//! is applied, what is read at start only is named and left. A file with a problem changes
//! nothing.
use super::{
    super::paint::{done, fail, say},
    REGISTRY,
    settings::{put_variable, set_slots},
};
use crate::{
    app::{
        Hub,
        catalog::State,
        events::{Added, OWNER},
    },
    config::{self, MAX_EVENT_ZONES, Says, Setting},
    log,
};
use std::{path::Path, sync::Arc};

/// What a file changed, for the last line.
#[derive(Default)]
struct Applied {
    settings: usize,
    permissions: usize,
    occluders: usize,
    zones: usize,
    started: usize,
    /// The names of what is read when the server starts only, each once.
    at_start: Vec<&'static str>,
}

pub(super) fn exec(shared: &Arc<Hub>, file: &str) {
    let Some(directory) = shared.config_directory.get() else {
        return fail("this server has no folder to read files from");
    };
    let reading = match read(directory, file) {
        Ok(reading) => reading,
        Err(why) => {
            fail(&why);
            return say(&format!("  {file} changed nothing"));
        }
    };
    let mut applied = Applied::default();
    // A value another file replaces is never set, not even for a moment.
    for statement in config::last_of_each(reading.statements) {
        if let Err(why) = applied.apply(shared, statement.says) {
            fail(&format!("{}: {why}", statement.spot));
        }
    }
    if !applied.at_start.is_empty() {
        say(&format!(
            "  read when the server starts, so left as they are: {}",
            applied.at_start.join(", ")
        ));
    }
    let said = applied.said();
    info!("setting", "read {file}: {said}");
    done(&format!("{file}: {said}"));
}

/// The settings that [`exec`] of `file` would change at once, by name; none of a file that does
/// not read, which changes nothing.
pub(in crate::console) fn live_settings_of(
    shared: &Hub,
    file: &str,
) -> impl Iterator<Item = &'static str> + use<> {
    let reading = shared.config_directory.get().and_then(|directory| {
        let root = directory.canonicalize().ok()?;
        let path = config::find(&root, file).ok()?;
        Some(config::read(&REGISTRY, &root, &path, false))
    });
    let statements = reading.map(|reading| reading.statements);
    let live = |says: &Says| match says {
        Says::Setting(setting, _) if says.start_only().is_none() => Some(setting.name),
        _ => None,
    };
    statements
        .into_iter()
        .flatten()
        .filter_map(move |statement| live(&statement.says))
}

/// What `file` of the server's folder and the files it includes say.
fn read(directory: &Path, file: &str) -> Result<config::Reading, String> {
    let root = directory
        .canonicalize()
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    let path = config::find(&root, file)?;
    let reading = config::read(&REGISTRY, &root, &path, false);
    if reading.problems.is_empty() {
        for note in &reading.notes {
            warn!("setting", "{note}");
        }
        Ok(reading)
    } else {
        Err(reading.problems.to_string())
    }
}

impl Applied {
    /// Applies one statement; or why the server did not take it.
    fn apply(&mut self, shared: &Arc<Hub>, says: Says) -> Result<(), String> {
        if let Some(name) = says.start_only() {
            if !self.at_start.contains(&name) {
                self.at_start.push(name);
            }
            return Ok(());
        }
        match says {
            Says::Setting(setting, value) => self.setting(shared, setting, &value),
            Says::Variable {
                name,
                value,
                secret,
            } => {
                if secret {
                    shared.hide_variable(&name);
                }
                self.variable(shared, &name, &value)
            }
            Says::Name(name) => {
                self.settings += usize::from(shared.name() != name);
                shared.rename(name);
                Ok(())
            }
            Says::Slots(slots) => {
                self.settings += usize::from(set_slots(shared, slots)?);
                Ok(())
            }
            Says::Permission(change) => {
                let mut permissions = shared
                    .permissions
                    .write()
                    .unwrap_or_else(|e| e.into_inner());
                // One that is there already changes nothing.
                self.permissions += usize::from(permissions.apply(&change).is_ok());
                Ok(())
            }
            Says::Occluder(line) => {
                shared.name_occluder(&line)?;
                self.occluders += 1;
                Ok(())
            }
            Says::EventZone(zone) => {
                if shared.add_event_zone(OWNER, zone) == Added::Full {
                    return Err(format!(
                        "at most {MAX_EVENT_ZONES} zones free of street events"
                    ));
                }
                self.zones += 1;
                Ok(())
            }
            Says::Start(name) => {
                self.start(shared, &name);
                Ok(())
            }
            // Read when the server starts: named above.
            Says::Listen(_) | Says::BlockedName(_) => Ok(()),
        }
    }

    fn setting(&mut self, shared: &Hub, setting: &Setting, value: &str) -> Result<(), String> {
        match setting.name {
            "voice_radius" => {
                let radius = value.parse().map_err(|_| "no such radius".to_owned())?;
                if shared.voice_radius() != Some(radius) {
                    shared
                        .set_voice_radius(radius)
                        .map_err(|error| error.to_string())?;
                    self.settings += 1;
                }
            }
            "verbosity" => {
                if let Some(level) = log::Level::parse(value).filter(|new| *new != log::level()) {
                    log::set_level(level);
                    self.settings += 1;
                }
            }
            name => return self.variable(shared, name, value),
        }
        Ok(())
    }

    fn variable(&mut self, shared: &Hub, name: &str, value: &str) -> Result<(), String> {
        self.settings += usize::from(put_variable(shared, name, value)?);
        Ok(())
    }

    /// Starts resource or `[category]` `name` unless it runs; one that runs is left alone.
    fn start(&mut self, shared: &Hub, name: &str) {
        let inside = format!("/{}/", name);
        let stopped = {
            let Ok(catalog) = shared.console.read() else {
                return;
            };
            let named = |resource: &&crate::app::catalog::ResourceState| {
                resource.name == name
                    || resource
                        .category
                        .as_ref()
                        .is_some_and(|path| format!("/{path}/").contains(&inside))
            };
            let known: Vec<_> = catalog.resources.iter().filter(named).collect();
            // One the console does not know may be new in the folder: the host looks for it.
            known.is_empty()
                || known
                    .iter()
                    .any(|resource| resource.state != State::Running)
        };
        if stopped {
            super::super::exec::forward(shared, &format!("start {name}"));
            self.started += 1;
        }
    }

    /// `3 settings changed, 1 resource or category started`; `nothing to change`.
    fn said(&self) -> String {
        let counts = [
            (self.settings, "setting", "changed"),
            (self.permissions, "permission", "added"),
            (self.occluders, "box", "put up"),
            (self.zones, "zone", "kept free"),
            (self.started, "start", "asked for"),
        ];
        let said: Vec<String> = counts
            .iter()
            .filter(|(count, ..)| *count > 0)
            .map(|(count, what, done)| {
                let plural = match *count {
                    1 => "",
                    _ if what.ends_with('x') => "es",
                    _ => "s",
                };
                format!("{count} {what}{plural} {done}")
            })
            .collect();
        if said.is_empty() {
            "nothing to change on the running server".to_owned()
        } else {
            said.join(", ")
        }
    }
}
