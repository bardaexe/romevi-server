// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A running resource: starting it, preparing its state, stopping it, and `require`.

use super::*;
use crate::{
    manifest::{Manifest, SCRIPT_EXTENSION},
    sandbox::{Sandbox, script_text},
};
use mlua::{Table, Value};
use romevi_session::resource::cache::CachedResource;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

/// `P.loading`: whether the resource's scripts are running for the first time.
const LOADING: &str = "loading";

/// A resource: its Lua state and the state its callbacks share with the runtime.
pub(crate) struct Resource {
    pub vm: Sandbox,
    pub state: Arc<Mutex<State>>,
}

impl Resource {
    /// A resource with nothing installed yet.
    pub(crate) fn bare(vm: Sandbox) -> Self {
        Self {
            vm,
            state: Arc::default(),
        }
    }
}

impl Runtime {
    /// Start the resource whose files `bundle` holds: its manifest, the API, then its scripts in
    /// the manifest's order. A start that fails leaves nothing of the resource behind.
    pub fn start(&mut self, bundle: &CachedResource) -> mlua::Result<()> {
        let name = bundle.info.name.as_str();
        romevi_session::resource::check_name(name).map_err(mlua::Error::external)?;
        if self.resources.contains_key(name) {
            return Err(mlua::Error::runtime("resource already started"));
        }
        let (file, source) = manifest_of(bundle)?;
        let manifest = Manifest::parse_file(file, source).map_err(mlua::Error::external)?;
        let vm = Sandbox::with_budget(Arc::clone(&self.budget), manifest.compatible_mode)?;
        let resource = Resource::bare(vm);
        if let Err(error) = self.prepare(&resource, bundle, &manifest) {
            if let Err(cleanup) = self.exports.remove(name) {
                self.record(format!("{name} startup cleanup: {cleanup}"));
            }
            // Dropped here: its Lua state goes with it.
            drop(resource);
            return Err(error);
        }
        self.resources.insert(name.to_owned(), resource);
        self.order.push(name.to_owned());
        self.started(name);
        Ok(())
    }

    /// Everything a resource gets before it runs, then its scripts, in the order the other
    /// modules rely on.
    pub(super) fn prepare(
        &self,
        resource: &Resource,
        bundle: &CachedResource,
        manifest: &Manifest,
    ) -> mlua::Result<()> {
        let name = bundle.info.name.as_str();
        self.install_classes(resource, bundle)?;
        super::permitted::install(resource, manifest)?;
        crate::classes::load(resource)?;
        let ran = install_require(resource, name, bundle, manifest)?;
        let scripts = manifest
            .scripts
            .iter()
            .filter_map(|path| {
                let text = std::str::from_utf8(script_text(bundle.files.get(path)?)).ok()?;
                Some((path.clone(), text.to_owned()))
            })
            .collect();
        crate::ingame::server::open(resource, scripts)?;
        lock(&resource.state)?.functions.joined = self.joined.clone();
        crate::classes::map::start(resource, bundle, &manifest.maps)?;
        // While its scripts load, `Database` answers at once (`api/database.lua`): what a script
        // registers is there when the resources after it start.
        let primitives = crate::primitives(&resource.vm.lua)?;
        primitives.set(LOADING, true)?;
        for path in &manifest.scripts {
            let Some(bytes) = bundle.files.get(path) else {
                return Err(mlua::Error::runtime(format!("missing script {path}")));
            };
            let bytes = script_text(bytes);
            // An earlier script required it: it ran then.
            if ran.contains_key(path.as_str())? {
                continue;
            }
            ran.raw_set(path.as_str(), true)?;
            let chunk = format!("@{name}/{path}");
            crate::classes::exec(resource, bytes, (chunk.as_str(), path.as_str()), &ran)?;
        }
        primitives.set(LOADING, false)?;
        let warnings = crate::ingame::server::finish(resource, name)?;
        resource.vm.warnings().add(warnings.len());
        let mut state = lock(&resource.state)?;
        for warning in warnings {
            state.outgoing.push_back(Outbound::Log {
                resource: name.to_owned(),
                message: format!("warning: {warning}"),
            });
        }
        Ok(())
    }

    /// The players and the clock, `print`, exports, HTTP, the API's classes and the
    /// host's initializers, in that order.
    fn install_classes(&self, resource: &Resource, bundle: &CachedResource) -> mlua::Result<()> {
        let name = bundle.info.name.as_str();
        let lua = &resource.vm.lua;
        {
            let players = self
                .players
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .clone();
            let mut state = lock(&resource.state)?;
            state.players = players;
            state.now = self.now;
            state.server_clock = self.server_clock.clone();
        }
        crate::output::install(resource, name)?;
        crate::exports::register(resource, name, &self.exports)?;
        crate::http::setup(resource, self.http_limits)?;
        crate::classes::install(
            resource,
            crate::classes::Context {
                name,
                bundle,
                convars: Arc::clone(&self.convars),
                aces: Arc::clone(&self.aces),
                exports: self.exports.clone(),
                budget: Arc::clone(&self.budget),
            },
        )?;
        if let Some(initialize) = &self.initializer {
            crate::classes::part(lua, "Runtime::configure's initializer", || {
                initialize(name, lua)
            })?;
        }
        for (index, initialize) in self.initializers.iter().enumerate() {
            let owner = format!("Runtime::also_configure's initializer {}", index + 1);
            crate::classes::part(lua, &owner, || initialize(name, lua))?;
        }
        Ok(())
    }

    /// Stop resource `name`: it hears `Resource.OnStopping` first, and once this returns nothing
    /// keeps its Lua state alive.
    pub fn stop(&mut self, name: &str) -> mlua::Result<()> {
        if !self.resources.contains_key(name) {
            return Err(mlua::Error::runtime("resource is not running"));
        }
        self.stopping(name);
        self.stop_functions(name);
        self.order.retain(|running| running != name);
        let resource = self.resources.remove(name);
        let moved = match resource.as_ref().map(|resource| resource.state.lock()) {
            Some(Ok(mut state)) => {
                let left = std::mem::take(&mut state.outgoing);
                drop(state);
                self.outgoing.extend(left);
                if self.outgoing.len() > QUEUE {
                    self.outgoing.truncate(QUEUE);
                    self.record("resource stop event limit".to_owned());
                }
                Ok(())
            }
            Some(Err(error)) => Err(mlua::Error::runtime(error.to_string())),
            None => Ok(()),
        };
        let removed = self.exports.remove(name);
        drop(resource);
        moved.and(removed)
    }

    /// Resource `name` stopped: what still waits to go out gives its page the keyboard or the
    /// mouse no more.
    pub fn drop_focus(&mut self, name: &str) {
        self.outgoing.retain(|out| {
            !matches!(out, Outbound::NuiFocus { resource, focus, cursor, .. }
                if resource == name && (*focus || *cursor))
        });
    }

    /// The running resources' names, in name order.
    pub fn names(&self) -> Vec<String> {
        self.resources.keys().cloned().collect()
    }

    /// How many warnings running resource `name` has shown.
    pub fn warnings(&self, name: &str) -> usize {
        let resource = self.resources.get(name);
        resource.map_or(0, |resource| resource.vm.warnings().count())
    }

    /// How long each running resource's scripts have run since it started, by name.
    pub fn script_time(&self) -> BTreeMap<String, std::time::Duration> {
        self.resources
            .iter()
            .map(|(name, resource)| (name.clone(), resource.vm.busy()))
            .collect()
    }
}

/// The manifest among `bundle`'s files: its name, and its text.
fn manifest_of(bundle: &CachedResource) -> mlua::Result<(&'static str, &[u8])> {
    use crate::manifest;
    let file = manifest::find(|name| bundle.files.contains_key(name))
        .map_err(|wrong| mlua::Error::runtime(format!("the resource {wrong}")))?;
    file.and_then(|file| Some((file, bundle.files.get(file)?.as_slice())))
        .ok_or_else(|| mlua::Error::runtime(format!("the resource has no {}", manifest::FILE)))
}

/// The script `require(wanted)` means: a name with the extension as written, any other with its
/// dots as folders and the extension.
fn required_path(wanted: &str) -> String {
    if wanted.ends_with(SCRIPT_EXTENSION) {
        return wanted.to_owned();
    }
    format!("{}{SCRIPT_EXTENSION}", wanted.replace('.', "/"))
}

/// The resource's `require`, and the table of the scripts that ran: by path, what each returned
/// (`true` for nothing, or while it is still running). Only the manifest's scripts can be
/// required, each once; a required script runs within the call.
pub(super) fn install_require(
    resource: &Resource,
    name: &str,
    bundle: &CachedResource,
    manifest: &Manifest,
) -> mlua::Result<Table> {
    let lua = &resource.vm.lua;
    let ran = lua.create_table()?;
    let scripts: BTreeMap<String, Vec<u8>> = manifest
        .scripts
        .iter()
        .filter_map(|path| Some((path.clone(), bundle.files.get(path)?.clone())))
        .collect();
    let (table, owner) = (ran.clone(), name.to_owned());
    let compatible = resource.vm.compatible();
    let require = lua.create_function(move |lua, wanted: mlua::String| {
        let wanted = wanted.to_str()?.to_owned();
        let path = required_path(&wanted);
        let path = path.as_str();
        let Some(bytes) = scripts.get(path) else {
            return Err(mlua::Error::runtime(format!(
                "require is limited to declared resource scripts: the manifest's `scripts` has \
                 no {path}"
            )));
        };
        let done: Value = table.raw_get(path)?;
        if !done.is_nil() {
            return Ok(done);
        }
        table.raw_set(path, true)?;
        let returned = lua
            .load(script_text(bytes))
            .set_mode(mlua::ChunkMode::Text)
            .set_name(format!("@{owner}/{path}"))
            .into_function()
            .map_err(|error| crate::failure::explain_syntax(error, bytes, compatible))
            .and_then(|chunk| chunk.call::<Value>(()));
        match returned {
            Ok(Value::Nil) => Ok(Value::Boolean(true)),
            Ok(value) => {
                table.raw_set(path, value.clone())?;
                Ok(value)
            }
            Err(error) => {
                table.raw_set(path, Value::Nil)?;
                Err(error)
            }
        }
    })?;
    lua.globals().set("require", require)?;
    Ok(ran)
}
