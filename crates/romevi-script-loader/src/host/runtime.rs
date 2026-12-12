//! Script-thread half. The native module and its Lua states never change threads.
use super::{Poll, outgoing, poll};
use crate::{Action, NativeBridge, Output, Plugin};
use romevi_session::resource::cache::CachedResource;
use std::{path::PathBuf, time::Instant};

#[derive(Default)]
pub struct Host {
    active: Option<Active>,
    failed: Option<u64>,
}
struct Active {
    generation: u64,
    plugin: Plugin,
    names: Vec<String>,
    started: Instant,
}
impl Host {
    /// Call on the same game script thread each time. The native callback has
    /// the ABI contract documented by Plugin::load, including during stop events.
    pub fn tick(&mut self, bridge: Option<NativeBridge>) -> Vec<String> {
        let (generation, bundles, incoming) = match poll() {
            Poll::Busy => return Vec::new(),
            Poll::Offline => return self.close(),
            Poll::Ready {
                generation,
                bundles,
                incoming,
            } => (generation, bundles, incoming),
        };
        // Only resources that ask for it run scripts in the game; the others' bundles hold
        // nothing but their page's manifest.
        let bundles = bundles.map(|bundles| {
            bundles
                .into_iter()
                .filter(legacy)
                .collect::<Vec<CachedResource>>()
        });
        let mut errors = Vec::new();
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.generation != generation)
        {
            errors.extend(self.close());
        }
        if self.failed == Some(generation) && bundles.is_none() {
            return errors;
        }
        if self.active.is_none() {
            // No legacy resource: the Lua runtime is not loaded at all.
            if bundles.as_ref().is_none_or(Vec::is_empty) {
                return errors;
            }
            let loaded = std::env::var_os("ROMEVI_SCRIPT_PLUGIN")
                .map(PathBuf::from)
                .ok_or_else(|| {
                    "ROMEVI_SCRIPT_PLUGIN must name the trusted local Lua runtime DLL".to_owned()
                })
                .and_then(|path| Plugin::load(&path, bridge).map_err(|error| error.to_string()));
            match loaded {
                Ok(plugin) => {
                    self.active = Some(Active {
                        generation,
                        plugin,
                        names: Vec::new(),
                        started: Instant::now(),
                    });
                    self.failed = None;
                }
                Err(error) => {
                    self.failed = Some(generation);
                    errors.push(error);
                    return errors;
                }
            }
        }
        let Some(active) = &mut self.active else {
            return errors;
        };
        if let Some(bundles) = bundles {
            for name in active.names.drain(..).rev() {
                stop(generation, &mut active.plugin, &name, &mut errors);
            }
            for bundle in bundles {
                match active.plugin.start(&bundle) {
                    Ok(output) => {
                        super::log(&bundle.info.name, "Started client resource");
                        active.names.push(bundle.info.name);
                        emit(generation, Ok(output), &mut errors);
                    }
                    Err(error) => errors.push(error.to_string()),
                }
            }
        }
        for event in incoming {
            if std::env::var("ROMEVI_SCRIPT_DIAGNOSTICS").as_deref() == Ok("1") {
                super::log(
                    "runtime",
                    &format!(
                        "Incoming Lua event {} on {:?}, {} active resources",
                        event.name,
                        std::thread::current().id(),
                        active.names.len()
                    ),
                );
            }
            emit(generation, active.plugin.event(&event), &mut errors);
        }
        emit(
            generation,
            active.plugin.tick(active.started.elapsed()),
            &mut errors,
        );
        errors
    }
    pub fn close(&mut self) -> Vec<String> {
        let mut errors = Vec::new();
        if let Some(mut active) = self.active.take() {
            for name in active.names.into_iter().rev() {
                stop(active.generation, &mut active.plugin, &name, &mut errors);
            }
        }
        self.failed = None;
        errors
    }
}
/// Whether the server sent this resource's client scripts to be run: its manifest for players
/// then starts with the setting (`Manifest::client_manifest` in romevi-script writes it).
fn legacy(bundle: &CachedResource) -> bool {
    bundle
        .files
        .get("manifest.lua")
        .is_some_and(|manifest| manifest.starts_with(LEGACY_LINE))
}
/// The first line of a legacy resource's manifest as players get it.
pub const LEGACY_LINE: &[u8] = b"legacy_client_scripts 'yes'\n";

fn stop(generation: u64, plugin: &mut Plugin, name: &str, errors: &mut Vec<String>) {
    let result = plugin.stop(name);
    if result.as_ref().is_ok_and(|output| output.errors.is_empty()) {
        super::log(name, "Stopped client resource");
    }
    emit(generation, result, errors);
}
fn emit(generation: u64, result: Result<Output, crate::Error>, errors: &mut Vec<String>) {
    match result {
        Ok(output) => {
            errors.extend(output.errors);
            for action in output.events {
                match action {
                    Action::Log { resource, message } => super::log(&resource, &message),
                    Action::Server(event) => {
                        if !outgoing(generation, event) {
                            errors.push("Lua event queue busy or session ended".into());
                        }
                    }
                    _ => errors.push("Client Lua produced an unsupported event direction".into()),
                }
            }
        }
        Err(error) => errors.push(error.to_string()),
    }
    errors.truncate(64);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn only_resources_that_ask_for_it_run_scripts_in_the_game() {
        let bundle = |manifest: &str| CachedResource {
            info: romevi_session::resource::ResourceInfo {
                name: "resource".into(),
                version_hash: String::new(),
            },
            files: BTreeMap::from([("manifest.lua".to_owned(), manifest.as_bytes().to_vec())]),
        };
        assert!(legacy(&bundle(
            "legacy_client_scripts 'yes'\nclient_scripts {\n  'client.lua',\n}\n"
        )));
        assert!(!legacy(&bundle("ui_page 'ui/index.html'\n")));
        assert!(!legacy(&bundle("")));
    }
}
