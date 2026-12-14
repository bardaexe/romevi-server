//! Script-thread half. The native module and its Lua states never change threads.
use super::{Poll, outgoing, poll};
use crate::{Action, Callback, NativeBridge, Output, Plugin, functions::Turn};
use romevi_session::resource::cache::CachedResource;
use std::time::Instant;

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
    /// `callbacks` are the pages' calls the legacy scripts took.
    pub fn tick(&mut self, bridge: Option<NativeBridge>, callbacks: Vec<Callback>) -> Turn {
        let mut turn = Turn::default();
        let (generation, bundles, incoming) = match poll() {
            Poll::Busy => return turn,
            Poll::Offline => {
                turn.errors = self.close();
                return turn;
            }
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
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.generation != generation)
        {
            turn.errors.extend(self.close());
        }
        if self.failed == Some(generation) && bundles.is_none() {
            return turn;
        }
        if self.active.is_none() {
            // No legacy resource: this half of the Lua runtime is not loaded.
            if bundles.as_ref().is_none_or(Vec::is_empty) {
                return turn;
            }
            match crate::load_local(bridge) {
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
                    turn.errors.push(error);
                    return turn;
                }
            }
        }
        let Some(active) = &mut self.active else {
            return turn;
        };
        if let Some(bundles) = bundles {
            for name in active.names.drain(..).rev() {
                stop(generation, &mut active.plugin, &name, &mut turn);
            }
            for bundle in bundles {
                match active.plugin.start(&bundle) {
                    Ok(output) => {
                        super::log(&bundle.info.name, "Started client resource");
                        active.names.push(bundle.info.name);
                        emit(generation, Ok(output), &mut turn);
                    }
                    Err(error) => turn.errors.push(error.to_string()),
                }
            }
        }
        for callback in callbacks {
            let result = active.plugin.callback(&callback);
            emit(generation, result, &mut turn);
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
            emit(generation, active.plugin.event(&event), &mut turn);
        }
        emit(
            generation,
            active.plugin.tick(active.started.elapsed()),
            &mut turn,
        );
        turn
    }
    pub fn close(&mut self) -> Vec<String> {
        let mut turn = Turn::default();
        if let Some(mut active) = self.active.take() {
            for name in active.names.into_iter().rev() {
                stop(active.generation, &mut active.plugin, &name, &mut turn);
            }
        }
        self.failed = None;
        turn.errors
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

fn stop(generation: u64, plugin: &mut Plugin, name: &str, turn: &mut Turn) {
    let result = plugin.stop(name);
    if result.as_ref().is_ok_and(|output| output.errors.is_empty()) {
        super::log(name, "Stopped client resource");
    }
    emit(generation, result, turn);
}
fn emit(generation: u64, result: Result<Output, crate::Error>, turn: &mut Turn) {
    match result {
        Ok(output) => {
            turn.errors.extend(output.errors);
            turn.pages.extend(output.pages);
            for action in output.events {
                match action {
                    Action::Log { resource, message } => super::log(&resource, &message),
                    Action::Server(event) => {
                        if !outgoing(generation, event) {
                            turn.errors
                                .push("Lua event queue busy or session ended".into());
                        }
                    }
                    _ => turn
                        .errors
                        .push("Client Lua produced an unsupported event direction".into()),
                }
            }
        }
        Err(error) => turn.errors.push(error.to_string()),
    }
    turn.errors.truncate(64);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    // phase 6: delete with the old API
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
