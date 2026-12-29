// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Starting and stopping resources: the host built on the resources folder, the start list,
//! a refresh, and the states the console shows.

use super::Host;
use super::packets::EVERYONE;
use crate::resources::api::{entity, files, player, storage};
use crate::resources::{
    catalog::{self, Bundle},
    entry,
};
use romevi_script::{Runtime, ScriptPlayer, manifest};
use romevi_session::packet::ToClient;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

/// A new script runtime, with the settings, the permissions and the clock of the server when
/// there is one.
fn runtime_of(world: Option<&std::sync::Weak<crate::app::Hub>>) -> Runtime {
    let mut runtime = Runtime::new();
    if let Some(shared) = world.and_then(std::sync::Weak::upgrade) {
        runtime.use_convars(Arc::clone(&shared.convars));
        crate::console::guard(&shared.permissions);
        runtime.use_permissions(Arc::clone(&shared.permissions));
        let started = shared.started;
        runtime.use_server_clock(move || crate::app::clock_since(started));
    }
    runtime
}

impl Host {
    #[cfg(test)]
    pub fn with_starts(
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
    ) -> anyhow::Result<Self> {
        Self::with_world(root, database, starts, None)
    }

    #[cfg(test)]
    pub fn with_world(
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
        world: Option<std::sync::Weak<crate::app::Hub>>,
    ) -> anyhow::Result<Self> {
        Self::with_assets(root, database, starts, catalog::Assets::new(), world)
    }

    /// A host on the resources folder `root` and the database `database`, with the start
    /// list's resources started. Only a database that cannot be opened is an error: a resource
    /// that does not load or start is in [`Host::failed`].
    pub fn with_assets(
        root: PathBuf,
        database: PathBuf,
        starts: Vec<String>,
        assets: catalog::Assets,
        world: Option<std::sync::Weak<crate::app::Hub>>,
    ) -> anyhow::Result<Self> {
        warn_duplicates(&root);
        let mut runtime = runtime_of(world.as_ref());
        storage::install(&mut runtime, storage::open(&database)?, world.clone());
        let data = database.parent().unwrap_or(std::path::Path::new("."));
        files::install(&mut runtime, data.join(files::FOLDER));
        let recordings = super::recordings::shared(&mut runtime, data, world.as_ref());
        // Everything is installed before a resource starts: scripts see it from the first line.
        let book = player::Players::default();
        player::install(&mut runtime, Arc::clone(&book), world.clone());
        let entity_data = entity::data::Shared::default();
        entity::data::install(&mut runtime, Arc::clone(&entity_data), world.clone());
        let ui = crate::resources::gameui::installed(&mut runtime, world.clone());
        let marks = crate::resources::marks::Shared::default();
        crate::resources::marks::install(&mut runtime, Arc::clone(&marks), world.clone());
        let particles = crate::resources::particles::installed(&mut runtime, world.clone());
        let models = crate::resources::models::installed(&mut runtime);
        let phones = crate::resources::api::phone::installed(&mut runtime, world.clone());
        let host = Self {
            world,
            entries: entry::Entries::default(),
            actions: Vec::new(),
            drained: Vec::new(),
            runtime,
            bundles: Vec::new(),
            queues: BTreeMap::new(),
            players: BTreeMap::new(),
            root,
            starts,
            assets,
            failed: Vec::new(),
            presence: BTreeMap::new(),
            packets: BTreeMap::new(),
            pushes: BTreeMap::new(),
            reports: BTreeMap::new(),
            published: None,
            hashes: crate::resources::assets::hash_cache::HashCache::open(data),
            assets_published: None,
            textures_told: Default::default(),
            old_manifests: Default::default(),
            listeners: BTreeMap::new(),
            in_world: std::collections::BTreeSet::new(),
            told: Default::default(),
            book,
            entity_data,
            ui,
            ui_maintained: None,
            marks,
            marks_maintained: None,
            particles,
            sight: Default::default(),
            models,
            phones,
            connections: BTreeMap::new(),
            photos: BTreeMap::new(),
            recordings,
            answers: BTreeMap::new(),
            script_time: Default::default(),
            #[cfg(test)]
            printed: Vec::new(),
        };
        Ok(host.started())
    }

    /// Itself, with the resources of its settings started.
    fn started(mut self) -> Self {
        let loaded = self.load(&self.starts.clone());
        self.start_loaded(loaded);
        self.warn_without_spawns();
        self
    }

    /// Start what loaded, dependencies first. A resource that fails to start, or whose
    /// dependency did, is flagged and left out; the others start regardless.
    pub(super) fn start_loaded(&mut self, loaded: catalog::Loaded) {
        self.failed = loaded.failed;
        for bundle in loaded.bundles {
            let name = bundle.info.name.clone();
            let started = match bundle
                .manifest
                .dependencies
                .iter()
                .find(|d| !self.runtime.names().contains(*d))
            {
                Some(dependency) => {
                    Err(format!("it depends on `{dependency}`, which did not start"))
                }
                None => match self.asset_clash(&bundle) {
                    Some(clash) => Err(clash),
                    None => self
                        .run_scripts(&bundle)
                        .map_err(|error| romevi_script::describe_failure(&name, &error)),
                },
            };
            match started {
                Ok(()) => {
                    info!("resource", "{name} started{}", self.summary(&bundle));
                    self.bundles.push(bundle);
                }
                Err(reason) => {
                    self.stopped(&name);
                    self.failed.push((name, reason));
                }
            }
        }
        for (name, reason) in &self.failed {
            error!("resource", "{name} did not start: {reason}");
        }
    }

    /// Stop every running resource, dependants first: before the server closes. What their stop
    /// handlers ask for goes with the next step's outgoing, so the resources' pages stay known.
    pub fn stop_all(&mut self) {
        let running: Vec<String> = self
            .bundles
            .iter()
            .rev()
            .map(|bundle| bundle.info.name.clone())
            .filter(|name| self.running(name))
            .collect();
        for name in &running {
            match self.runtime.stop(name) {
                Ok(()) => info!("resource", "{name} stopped"),
                Err(error) => error!("resource", "{name} did not stop cleanly: {error}"),
            }
            self.stopped(name);
        }
    }

    /// The resources the console knows: running, failed, and the rest it could start; and the
    /// categories (`[core]`) in the resources folder.
    /// Reads each running resource's script time so far (`resources::script_time`).
    pub fn measure_script_time(&mut self, now: std::time::Instant) {
        self.script_time.update(now, self.runtime.script_time());
    }

    pub fn states(&self) -> (Vec<crate::resources::listing::ResourceState>, Vec<String>) {
        use crate::resources::listing::{ResourceState, State};
        let running = self.runtime.names();
        let index = catalog::Index::scan(&self.root);
        let mut names: std::collections::BTreeSet<String> = self.assets.keys().cloned().collect();
        for (name, folders) in &index.resources {
            // A folder whose manifest has a name that is not read is listed too: starting it
            // says so.
            if folders.iter().any(|folder| {
                let folder = self.root.join(folder);
                manifest::NAMES
                    .iter()
                    .any(|file| folder.join(file).is_file())
            }) {
                names.insert(name.clone());
            }
        }
        names.extend(running.iter().cloned());
        names.extend(self.failed.iter().map(|(name, _)| name.clone()));
        let resources = names
            .into_iter()
            .map(|name| {
                let state = if running.contains(&name) {
                    State::Running
                } else if let Some((_, why)) = self.failed.iter().find(|(n, _)| *n == name) {
                    State::Failed(why.clone())
                } else {
                    State::Stopped
                };
                let category = index
                    .resources
                    .get(&name)
                    .and_then(|folders| folders.first())
                    .and_then(|folder| folder.parent())
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .map(|parent| parent.to_string_lossy().replace('\\', "/"));
                ResourceState {
                    from_portal: self.assets.contains_key(&name),
                    script_time: self
                        .script_time
                        .rate(&name)
                        .filter(|_| state == State::Running),
                    name,
                    state,
                    category,
                }
            })
            .collect();
        (resources, index.categories.into_keys().collect())
    }

    /// `refresh`: every resource restarts from its files; the players stay.
    pub(super) fn refresh(&mut self) -> anyhow::Result<()> {
        info!(
            "resource",
            "refreshing: every resource restarts from its files"
        );
        warn_duplicates(&self.root);
        let starts = self.starts.clone();
        let loaded = self.load(&starts);
        let running: Vec<String> = self
            .bundles
            .iter()
            .rev()
            .map(|bundle| bundle.info.name.clone())
            .filter(|name| self.running(name))
            .collect();
        for name in running {
            self.runtime.stop(&name)?;
            self.stopped(&name);
            debug!("resource", "{name} stopped");
        }
        self.bundles.clear();
        self.start_loaded(loaded);
        let players: Vec<ScriptPlayer> = self.players.values().cloned().collect();
        self.runtime.set_players(&players);
        for id in self.players.keys() {
            self.runtime.player_joined(*id);
        }
        Ok(())
    }

    /// Loads `names` and starts those that are not running, dependencies first (a dependency
    /// among them starts before what needs it). Returns why each that did not start did not.
    pub(super) fn start_many(&mut self, names: &[String]) -> Vec<String> {
        let loaded = self.load(names);
        let mut failures: Vec<String> = Vec::new();
        for (name, why) in loaded.failed {
            if names.contains(&name) {
                failures.push(format!("{name} did not load: {why}"));
                self.failed.retain(|(n, _)| *n != name);
                self.failed.push((name, why));
            }
        }
        for bundle in loaded.bundles {
            let name = bundle.info.name.clone();
            if self.running(&name) || !names.contains(&name) {
                continue;
            }
            let started = match bundle
                .manifest
                .dependencies
                .iter()
                .find(|d| !self.running(d))
            {
                Some(missing) => Err(format!(
                    "it depends on `{missing}`, which is not running; start it first"
                )),
                None => match self.asset_clash(&bundle) {
                    Some(clash) => Err(clash),
                    None => self
                        .run_scripts(&bundle)
                        .map_err(|error| romevi_script::describe_failure(&name, &error)),
                },
            };
            self.failed.retain(|(n, _)| *n != name);
            match started {
                Ok(()) => {
                    info!("resource", "{name} started{}", self.summary(&bundle));
                    self.bundles.retain(|b| b.info.name != name);
                    self.bundles.push(bundle);
                }
                Err(why) => {
                    self.stopped(&name);
                    failures.push(format!("{name} did not start: {why}"));
                    self.failed.push((name, why));
                }
            }
        }
        self.runtime
            .set_players(&self.players.values().cloned().collect::<Vec<_>>());
        failures
    }

    #[cfg(test)]
    pub fn running_names(&self) -> Vec<String> {
        self.runtime.names()
    }

    /// Whether the runtime runs a resource called `name`.
    pub(super) fn running(&self, name: &str) -> bool {
        self.runtime.names().iter().any(|running| running == name)
    }

    /// Stops one resource; refused while a running resource depends on it.
    pub(super) fn stop_one(&mut self, name: &str) -> anyhow::Result<()> {
        if !self.running(name) {
            anyhow::bail!("{name} is not running (`resources` lists what runs)");
        }
        let running = self.runtime.names();
        if let Some(dependant) = self.bundles.iter().find(|bundle| {
            running.contains(&bundle.info.name)
                && bundle.manifest.dependencies.iter().any(|d| d == name)
        }) {
            anyhow::bail!("{} depends on {name}; stop it first", dependant.info.name);
        }
        self.runtime.stop(name)?;
        self.stopped(name);
        self.starts.retain(|start| start != name);
        info!("resource", "{name} stopped");
        Ok(())
    }

    /// Loads one resource again from its files (or the portal's copy) and starts it.
    pub(super) fn start_one(&mut self, name: &str) -> anyhow::Result<()> {
        if self.running(name) {
            anyhow::bail!("{name} is already running");
        }
        let loaded = self.load(&[name.to_owned()]);
        if let Some((_, why)) = loaded.failed.iter().find(|(failed, _)| failed == name) {
            let why = why.clone();
            self.flag(name, &why);
            anyhow::bail!("{name} did not load: {why}");
        }
        let Some(bundle) = loaded
            .bundles
            .into_iter()
            .find(|bundle| bundle.info.name == name)
        else {
            anyhow::bail!("{name} did not load");
        };
        if let Some(missing) = bundle
            .manifest
            .dependencies
            .iter()
            .find(|dependency| !self.running(dependency))
        {
            anyhow::bail!("{name} depends on `{missing}`, which is not running; start it first");
        }
        if let Some(clash) = self.asset_clash(&bundle) {
            self.flag(name, &clash);
            anyhow::bail!("{name} did not start: {clash}");
        }
        if let Err(error) = self.run_scripts(&bundle) {
            let reason = romevi_script::describe_failure(name, &error);
            self.stopped(name);
            self.flag(name, &reason);
            anyhow::bail!("{name} did not start: {reason}");
        }
        let players: Vec<ScriptPlayer> = self.players.values().cloned().collect();
        self.runtime.set_players(&players);
        info!("resource", "{name} started{}", self.summary(&bundle));
        self.failed.retain(|(failed, _)| failed != name);
        self.bundles.retain(|kept| kept.info.name != name);
        self.bundles.push(bundle);
        if !self.starts.iter().any(|start| start == name) {
            self.starts.push(name.to_owned());
        }
        Ok(())
    }

    /// " · 2 scripts · 1 warning": what a started resource runs, and how many `warning:` lines it
    /// wrote while it started.
    fn summary(&self, bundle: &Bundle) -> String {
        let what = describe(bundle);
        match self.runtime.warnings(&bundle.info.name) {
            0 => what,
            1 => format!("{what} · 1 warning"),
            n => format!("{what} · {n} warnings"),
        }
    }

    /// Resource `name` did not load or start, for `why`.
    pub(super) fn flag(&mut self, name: &str, why: &str) {
        self.failed.retain(|(failed, _)| failed != name);
        self.failed.push((name.to_owned(), why.to_owned()));
    }

    /// Resource `name` stopped, or did not start after its scripts ran: what it took is given
    /// back as at a stop (its interiors' sets, map parts, phone screens, pages, marks, particle
    /// effects), the
    /// peds and objects it made leave the world (`World::resource_stopped`), and it lets go of
    /// the players it held while they connected. The keyboard and mouse its page had go back to
    /// the players at once: a game keeps the page of a resource that starts again with the same
    /// files, and would keep its hold on them.
    pub(super) fn stopped(&mut self, name: &str) {
        self.recordings_stopped(name);
        self.runtime.drop_focus(name);
        let paged = |bundle: &Bundle| {
            bundle.info.name == name && bundle.ui.as_ref().is_some_and(|ui| ui.index.page.is_some())
        };
        if self.bundles.iter().any(paged) {
            self.send(
                EVERYONE,
                &ToClient::NuiFocus {
                    resource: name.to_owned(),
                    focus: false,
                    cursor: false,
                },
            );
        }
        crate::resources::api::phone::lock(&self.phones).stopped(name);
        player::stopped(&self.book, name);
        player::screens::stopped(&self.book, name);
        player::sky::with_skies_and_spawned(&self.book, |skies, spawned| {
            skies.stopped(name, spawned, std::time::Instant::now());
        });
        crate::resources::gameui::lock(&self.ui)
            .registry
            .stopped(name);
        // What it sends goes with the next turn's outgoing.
        crate::resources::marks::lock(&self.marks)
            .registry
            .stopped(name);
        crate::resources::particles::lock(&self.particles)
            .registry
            .stopped(name);
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) {
            shared.dispatch(shared.world(|world| world.resource_stopped(name)));
            // Those it held while they connected: let in when nobody else holds them.
            shared.arrivals_stopped(name);
            shared.voice_playbacks_stopped(name);
            shared.guard_resource_stopped(name);
        }
    }
}

/// Two resource folders of one name: neither loads until one is renamed. Said once per scan.
pub(super) fn warn_duplicates(root: &std::path::Path) {
    let index = catalog::Index::scan(root);
    for (name, folders) in index.duplicates() {
        warn!(
            "resource",
            "{} folders are called {name}: {}; rename all but one",
            folders.len(),
            folders
                .iter()
                .map(|f| root.join(f).display().to_string())
                .collect::<Vec<_>>()
                .join(" and ")
        );
    }
}

/// " · 2 scripts": what a started resource runs, for the log.
pub(super) fn describe(bundle: &Bundle) -> String {
    let scripts = match bundle.manifest.scripts.len() {
        0 => String::new(),
        1 => " · 1 script".to_owned(),
        n => format!(" · {n} scripts"),
    };
    let scripts = match crate::resources::assets::scan::archetype_files(&bundle.streamed) {
        0 => scripts,
        1 => format!("{scripts} · 1 archetype file"),
        n => format!("{scripts} · {n} archetype files"),
    };
    let Some(ui) = &bundle.ui else {
        return scripts;
    };
    let pages = match (&ui.index.page, ui.index.dui_pages.len()) {
        (Some(page), 0) => format!("page {page}"),
        (Some(page), 1) => format!("page {page} and 1 in the world"),
        (Some(page), n) => format!("page {page} and {n} in the world"),
        (None, 1) => format!("page {} in the world", ui.index.dui_pages[0]),
        (None, n) => format!("{n} pages in the world"),
    };
    format!(
        "{scripts} · {pages} ({} files, {:.1} MiB)",
        ui.index.files.len(),
        ui.index.size() as f64 / catalog::BYTES_IN_MIB
    )
}
