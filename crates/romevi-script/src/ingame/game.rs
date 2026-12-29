// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! In-game functions in a player's game: the server's definitions compiled in one Lua state
//! per resource (the game's narrow sandbox, `Sandbox::for_game`), and their runs, as threads,
//! resumed once a frame within a time budget.
//!
//! What a run gives back (`fn.done`, `fn.failed`, `fn.report`) and what it does with the
//! resource's page ([`Page`]) come out of [`Runner::take`].

use super::{
    MAX_FUNCTIONS, describe,
    keys::{self, Keys},
    source,
};
use crate::to_lua;
use crate::{
    runtime::{Game, Outbound, Resource},
    sandbox::Sandbox,
};
use mlua::{Function, MultiValue, ThreadStatus, Value};
use romevi_session::packet::{self, Page, ToServer};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, atomic::AtomicUsize},
    time::{Duration, Instant},
};

mod drivetrain;
mod dui;
mod dui_focus;
mod dui_model;
mod dui_phone;
mod gfx;
mod install;
mod keyboard;
mod map_props;
mod profile;
mod space;

use dui::*;
use dui_model::*;
use gfx::*;
use install::*;
use keyboard::*;
use space::*;

/// The most runs one resource has going in a game.
pub const MAX_RUNS: usize = 64;
/// Messages (`task:Send`) a run has not taken yet; the oldest go first.
const MAX_INBOX: usize = 64;
/// Page callbacks one resource takes in the game.
const MAX_CALLBACKS: usize = 64;
/// What one resource says to its page in one frame.
const MAX_PAGES: usize = 256;
/// The largest results a run hands back.
const MAX_RESULTS: usize = packet::MAX_PACKET - 1024;
/// The deepest line an in-game function starts on.
const MAX_LINE: u32 = 200_000;
/// The longest file name of an in-game function's source.
const MAX_FILE_NAME: usize = 256;

const BUILT_INS: &str = include_str!("builtins.lua");

/// What the runner has to say since it was last asked.
#[derive(Debug, Default)]
pub struct Turn {
    /// For the server: `fn.done`, `fn.failed`, `fn.report`.
    pub packets: Vec<ToServer>,
    /// For the resources' pages in this game.
    pub pages: Vec<Page>,
    /// `print` in an in-game function: resource, message.
    pub logs: Vec<(String, String)>,
    /// What went wrong outside any run (a definition the game could not compile).
    pub errors: Vec<String>,
}

pub struct Runner {
    spaces: BTreeMap<String, Space>,
    budget: Arc<AtomicUsize>,
    game: Option<Arc<dyn Game>>,
    now: Duration,
    /// The server's clock as the frame gave it (`Timer.ServerNow`); none before the first view.
    server_clock: Arc<Mutex<Option<u32>>>,
    keys: Arc<Mutex<Keyboard>>,
    /// When the last reports were made, all resources together.
    reports: Arc<Mutex<VecDeque<Duration>>>,
    /// The pages drawn into the world, all resources together.
    duis: Arc<Mutex<Duis>>,
    /// The game movies, all resources together.
    gfxs: Arc<Mutex<Gfxs>>,
    turn: Turn,
    cursor: usize,
    /// Frames counted, and how many of them ran out of time with runs left to resume: said in
    /// the log every [`SHORT_EVERY`] frames when any did.
    short: (u32, u32),
    /// Recordings of the functions, when the player switched them on.
    recordings: Option<profile::Recordings>,
}

/// How many frames the runner counts before it says how many ran out of time.
const SHORT_EVERY: u32 = 600;

/// What the in-game API's functions reach, from inside Lua.
#[derive(Default)]
struct Shared {
    /// The run being resumed (or whose message is being handled).
    current: Option<u64>,
    /// `Server.OnMessage` handlers, by run.
    handlers: BTreeMap<u64, Function>,
    packets: Vec<ToServer>,
    pages: Vec<Page>,
    /// `Nui.OnCallback` in the game, by name, until the last run that answers the name ends
    /// (`api.lua` knows the runs and says which one a handler acts for).
    callbacks: BTreeMap<String, Function>,
}

fn locked<T>(mutex: &Mutex<T>) -> mlua::Result<std::sync::MutexGuard<'_, T>> {
    mutex
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))
}

impl Runner {
    /// `game` runs the natives (none: in-game functions call none).
    pub fn new(game: Option<Arc<dyn Game>>) -> Self {
        Self {
            spaces: BTreeMap::new(),
            budget: Arc::new(AtomicUsize::new(crate::sandbox::INSTRUCTIONS)),
            gfxs: Arc::new(Mutex::new(Gfxs::new(game.clone()))),
            game,
            now: Duration::ZERO,
            server_clock: Arc::default(),
            keys: Arc::default(),
            reports: Arc::default(),
            duis: Arc::default(),
            turn: Turn::default(),
            cursor: 0,
            short: (0, 0),
            recordings: None,
        }
    }

    /// Record the in-game functions from now on, a file a minute in `folder`: the player's own wish,
    /// for a resource they work on.
    pub fn record(&mut self, folder: std::path::PathBuf) {
        self.recordings = Some(profile::Recordings::new(folder));
    }

    /// The resources that have in-game functions here.
    pub fn resources(&self) -> Vec<String> {
        self.spaces.keys().cloned().collect()
    }

    /// What was said since the last call.
    pub fn take(&mut self) -> Turn {
        for (name, space) in &self.spaces {
            if let Ok(mut state) = space.resource.state.lock() {
                for outbound in state.outgoing.drain(..) {
                    if let Outbound::Log { message, .. } = outbound {
                        self.turn.logs.push((name.clone(), message));
                    }
                }
            }
            if let Ok(mut shared) = space.shared.lock() {
                self.turn.packets.append(&mut shared.packets);
                self.turn.pages.append(&mut shared.pages);
            }
        }
        std::mem::take(&mut self.turn)
    }

    /// What an in-game function of `resource` finds here (`crate::surface`).
    pub(crate) fn surface(&mut self, resource: &str) -> mlua::Result<Vec<crate::surface::Global>> {
        let space = self.space(resource).map_err(mlua::Error::runtime)?;
        crate::surface::list(&space.resource.vm.lua)
    }

    /// What the class helper recorded in `resource`'s space here (`crate::surface`).
    pub(crate) fn records(
        &mut self,
        resource: &str,
    ) -> mlua::Result<Vec<crate::surface::ClassRecord>> {
        let space = self.space(resource).map_err(mlua::Error::runtime)?;
        crate::classes::record(&space.resource.vm.lua)
    }

    /// The space of `resource`, made the first time it is needed, in Pluto's default mode
    /// unless a definition made it in the other.
    fn space(&mut self, resource: &str) -> Result<&mut Space, String> {
        let compatible = self
            .spaces
            .get(resource)
            .is_some_and(|space| space.resource.vm.compatible());
        self.space_in(resource, compatible)
    }

    /// The space of `resource` in the language mode `compatible`. One in the other mode (the
    /// resource restarted with a changed manifest) goes, with everything in it.
    fn space_in(&mut self, resource: &str, compatible: bool) -> Result<&mut Space, String> {
        if self
            .spaces
            .get(resource)
            .is_some_and(|space| space.resource.vm.compatible() != compatible)
        {
            self.forget(resource);
        }
        if !self.spaces.contains_key(resource) {
            romevi_session::resource::check_name(resource).map_err(|e| e.to_string())?;
            let space = self
                .make(resource, compatible)
                .map_err(|error| format!("{resource}: {}", describe(&error)))?;
            if let Some(recordings) = &mut self.recordings {
                recordings.follow(resource, space.resource.vm.recorder());
            }
            self.spaces.insert(resource.to_owned(), space);
        }
        self.spaces
            .get_mut(resource)
            .ok_or_else(|| "no such resource".to_owned())
    }

    fn make(&self, name: &str, compatible: bool) -> mlua::Result<Space> {
        let sandbox = Sandbox::for_game(Arc::clone(&self.budget), compatible)?;
        let resource = Resource::bare(sandbox);
        let lua = &resource.vm.lua;
        crate::output::install(&resource, name)?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let primitives = crate::classes::install_game(&resource, name)?;
        crate::classes::part(lua, "ingame/game.rs", || {
            self.install_api(&primitives, &shared, &resource, name)?;
            install_page(lua, &primitives, &shared, name)?;
            install_dui(lua, &primitives, &shared, &self.duis, name)?;
            install_gfx(lua, &primitives, &shared, &self.gfxs, name)
        })?;
        crate::classes::load_game(&resource)?;
        let built_in = lua
            .load(BUILT_INS)
            .set_name("=romevi")
            .eval::<BTreeMap<String, Function>>()?;
        Ok(Space {
            name: name.to_owned(),
            resource,
            shared,
            duis: Arc::clone(&self.duis),
            gfxs: Arc::clone(&self.gfxs),
            functions: BTreeMap::new(),
            broken: BTreeMap::new(),
            built_in,
            runs: BTreeMap::new(),
            keys: Arc::clone(&self.keys),
            resume_from: 0,
        })
    }

    /// `fn.define`: compile the function, under the globals that hold it on the server, in the
    /// language mode of its resource.
    pub fn define(&mut self, resource: &str, function: &packet::Function, compatible: bool) {
        let place = format!("{}:{}", function.file, function.line);
        let checked = (|| {
            if function.source.len() > packet::MAX_FUNCTION
                || function.file.len() > MAX_FILE_NAME
                || !function.file.starts_with(&format!("{resource}/"))
                || function.line == 0
                || function.line > MAX_LINE
                || function.names.len() > MAX_FUNCTIONS
            {
                return Err("the definition is malformed".to_owned());
            }
            if packet::Function::hash_of(&function.file, function.line, &function.source)
                != function.hash
            {
                return Err("the definition does not match its hash".to_owned());
            }
            Ok(())
        })();
        let space = match self.space_in(resource, compatible) {
            Ok(space) => space,
            Err(error) => {
                self.turn.errors.push(error);
                return;
            }
        };
        let compiled = checked.and_then(|()| {
            if space.functions.len() >= MAX_FUNCTIONS {
                return Err(format!(
                    "a resource defines at most {MAX_FUNCTIONS} in-game functions"
                ));
            }
            space.compile(function).map_err(|error| describe(&error))
        });
        match compiled {
            Ok(compiled) => {
                space.broken.remove(&function.hash);
                space.functions.insert(function.hash.clone(), compiled);
            }
            Err(error) => {
                space.broken.insert(function.hash.clone(), error.clone());
                self.turn
                    .errors
                    .push(format!("{resource}: in-game function at {place}: {error}"));
            }
        }
    }

    /// `fn.forget`: the resource stopped; its functions, runs and DUIs go, and its page's
    /// callbacks are the server's again.
    pub fn forget(&mut self, resource: &str) {
        if self.spaces.remove(resource).is_some() {
            if let Ok(mut gfxs) = self.gfxs.lock() {
                gfxs.end(resource, None);
            }
            if let Ok(mut duis) = self.duis.lock() {
                let gone = duis.end(resource, None);
                self.turn
                    .pages
                    .extend(gone.into_iter().map(|id| Page::DuiDelete { id }));
            }
            self.turn.pages.push(Page::Release {
                resource: resource.to_owned(),
            });
        }
    }

    /// `fn.run`: start a run, resumed from the next frame on.
    pub fn run(&mut self, resource: &str, task: u64, function: &str, args: Vec<serde_json::Value>) {
        let now = self.now;
        // It sees the keys from its first turn on.
        let seen = self.keys.lock().map_or(0, |keys| keys.frame);
        let started = self.space(resource).and_then(|space| {
            let compiled = space
                .built_in
                .get(function)
                .or_else(|| space.functions.get(function))
                .cloned()
                .ok_or_else(|| match space.broken.get(function) {
                    Some(why) => format!("the game could not load the function: {why}"),
                    None => format!(
                        "{} (its definition was lost); restarting the resource sends it again",
                        super::LOST
                    ),
                })?;
            if space.runs.len() >= MAX_RUNS {
                return Err(format!(
                    "a resource has at most {MAX_RUNS} in-game runs going in one game"
                ));
            }
            if space.runs.contains_key(&task) {
                return Ok(());
            }
            let thread = space
                .resource
                .vm
                .lua
                .create_thread(compiled)
                .map_err(|error| describe(&error))?;
            space.runs.insert(
                task,
                Run {
                    thread,
                    due: now,
                    args: Some(args),
                    inbox: VecDeque::new(),
                    seen,
                },
            );
            Ok(())
        });
        if let Err(error) = started {
            self.turn.packets.push(ToServer::Failed { task, error });
        }
    }

    /// `fn.send`: data for a run's `Server.OnMessage`.
    pub fn send(&mut self, resource: &str, task: u64, data: serde_json::Value) {
        if let Some(run) = self
            .spaces
            .get_mut(resource)
            .and_then(|space| space.runs.get_mut(&task))
        {
            if run.inbox.len() >= MAX_INBOX {
                run.inbox.pop_front();
            }
            run.inbox.push_back(data);
        }
    }

    /// `fn.cancel`: stop a run; nothing is answered.
    pub fn cancel(&mut self, resource: &str, task: u64) {
        if let Some(space) = self.spaces.get_mut(resource)
            && space.runs.remove(&task).is_some()
        {
            space.ended(task);
        }
    }

    /// Whether the resource's code here took the page's callback `name`.
    pub fn takes(&self, resource: &str, name: &str) -> bool {
        self.spaces.get(resource).is_some_and(|space| {
            space
                .shared
                .lock()
                .is_ok_and(|shared| shared.callbacks.contains_key(name))
        })
    }

    /// The resource's page called `name` (a callback the game took): run the handler with the
    /// body and a function that answers.
    pub fn callback(&mut self, resource: &str, name: &str, id: u64, body: &serde_json::Value) {
        let Some(space) = self.spaces.get(resource) else {
            self.turn.pages.push(Page::Reply {
                id,
                status: crate::runtime::STATUS_NOT_FOUND,
                body: serde_json::json!({"error": "no such callback"}),
            });
            return;
        };
        let handler = space
            .shared
            .lock()
            .ok()
            .and_then(|shared| shared.callbacks.get(name).cloned());
        let Some(handler) = handler else {
            self.turn.pages.push(Page::Reply {
                id,
                status: crate::runtime::STATUS_NOT_FOUND,
                body: serde_json::json!({"error": "no such callback"}),
            });
            return;
        };
        let answered = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let lua = &space.resource.vm.lua;
        let result = (|| {
            let (once, shared) = (Arc::clone(&answered), Arc::clone(&space.shared));
            let reply = lua.create_function(move |lua, value: Value| {
                if once.swap(true, std::sync::atomic::Ordering::AcqRel) {
                    return Ok(());
                }
                let body: serde_json::Value = crate::from_lua(lua, value)?;
                locked(&shared)?.pages.push(Page::Reply {
                    id,
                    status: crate::runtime::STATUS_OK,
                    body,
                });
                Ok(())
            })?;
            let thread = lua.create_thread(handler)?;
            let args = MultiValue::from_iter([to_lua(lua, body)?, Value::Function(reply)]);
            let result = space.resource.vm.resume(&thread, args);
            space.set_current(None);
            result?;
            if thread.status() == ThreadStatus::Resumable {
                return Err(mlua::Error::runtime("a page callback cannot wait"));
            }
            Ok(())
        })();
        if let Err(error) = result {
            if !answered.swap(true, std::sync::atomic::Ordering::AcqRel) {
                self.turn.pages.push(Page::Reply {
                    id,
                    status: crate::runtime::STATUS_FAILED,
                    body: serde_json::json!({"error": "the callback failed"}),
                });
            }
            self.turn.errors.push(format!(
                "{resource}/page callback {name}: {}",
                describe(&error)
            ));
        }
    }

    /// One frame: the keys, then the runs that are due, round the resources, until `budget`
    /// is spent (the rest go on next frame).
    pub fn frame(&mut self, now: Duration, mut keys: Keys, budget: Duration) {
        let deadline = Instant::now() + budget;
        self.now = now;
        if let Some(recordings) = &mut self.recordings {
            self.turn.errors.extend(recordings.frame(now));
        }
        if let Ok(mut duis) = self.duis.lock() {
            duis.models.frame(std::mem::take(&mut keys.screens));
            duis.focused = keys.focus;
        }
        if let Ok(mut keyboard) = self.keys.lock() {
            keyboard.next(keys);
        }
        let names: Vec<String> = self.spaces.keys().cloned().collect();
        if names.is_empty() {
            return;
        }
        let (mut done, mut cut) = (0, false);
        for offset in 0..names.len() {
            if Instant::now() >= deadline {
                cut = true;
                break;
            }
            let name = &names[(self.cursor + offset) % names.len()];
            if let Some(space) = self.spaces.get_mut(name) {
                if let Ok(mut state) = space.resource.state.lock() {
                    state.now = now;
                }
                cut |= space.step(now, deadline, &mut self.turn.packets);
            }
            done += 1;
        }
        self.cursor = (self.cursor + done.max(1)) % names.len();
        self.short.0 += 1;
        self.short.1 += u32::from(cut);
        if self.short.0 >= SHORT_EVERY {
            if self.short.1 > 0 {
                self.turn.errors.push(format!(
                    "in-game functions had more to do than their {} ms a frame in {} of the \
                     last {SHORT_EVERY} frames: the runs left out of a frame went on in the next",
                    budget.as_millis(),
                    self.short.1
                ));
            }
            self.short = (0, 0);
        }
    }
}

#[cfg(test)]
mod spaces_tests;
#[cfg(test)]
mod tests;
