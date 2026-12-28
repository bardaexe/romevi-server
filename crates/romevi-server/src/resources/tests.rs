// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the resources' tests share: a folder of resources, a host on it, what scripts report
//! with `seen`, a player, a game's frame.

use super::host::Host;
use romevi_script::ScriptPlayer;
use romevi_session::resource::Event;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

/// Makes each fixture's folder its own within this process; the process id across processes.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// A folder of resources for one test, removed when the fixture is dropped.
pub(super) struct Fixture(pub(super) PathBuf);

impl Fixture {
    /// A new, empty folder under the system's temporary folder.
    pub(super) fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-resources-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // A folder left by an earlier process of the same id is emptied first.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    /// The resource `name`: its `manifest.toml`, and its `server.lua`, which starts with
    /// [`SEEN`] on the script's first line.
    pub(super) fn resource(&self, name: &str, manifest: &str, server: &str) {
        let folder = self.0.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.toml"), manifest).unwrap();
        std::fs::write(folder.join("server.lua"), format!("{SEEN}{server}")).unwrap();
    }

    /// A host on this folder, without a server, with `starts` started.
    pub(super) fn host(&self, starts: &[&str]) -> Host {
        Host::with_starts(
            self.0.clone(),
            self.0.join("framework.sqlite"),
            starts.iter().map(|name| (*name).to_owned()).collect(),
        )
        .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("{} was not removed: {error}", self.0.display());
        }
    }
}
/// A permission line, as server.toml would apply it.
pub(super) fn grant(host: &Host, line: &str) {
    host.runtime
        .permissions()
        .write()
        .unwrap()
        .apply(&romevi_script::ace::Change::parse(line).unwrap().unwrap())
        .unwrap();
}

/// The first line of the tests' scripts: `seen(...)` reports values to the test, as one printed
/// line of JSON that [`seen`] takes back. A `nil` among them is `null`. It ends without a line
/// break, so the script's own lines keep their numbers.
pub(super) const SEEN: &str = "local function seen(...) local parts = {} for i = 1, select('#', ...) do \
    local value = select(i, ...) parts[i] = value == nil and 'null' or Json.Encode(value) end \
    print('seen [' .. table.concat(parts, ',') .. ']') end ";

/// What the resources reported with `seen` since the last call, each as its values, in order.
pub(super) fn seen(host: &mut Host) -> Vec<Vec<serde_json::Value>> {
    let mut found = Vec::new();
    host.printed
        .retain(|(_, message)| match message.strip_prefix("seen ") {
            Some(json) => {
                found.push(serde_json::from_str(json).expect("seen reports JSON"));
                false
            }
            None => true,
        });
    found
}

/// What the resources reported with `seen` since the last call, by the first value (a name).
pub(super) fn seen_named(host: &mut Host) -> Vec<(String, Vec<serde_json::Value>)> {
    seen(host)
        .into_iter()
        .map(|mut values| {
            let name = values.remove(0).as_str().expect("a name first").to_owned();
            (name, values)
        })
        .collect()
}

pub(super) fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: Some(format!("romevi:{id}")),
        coords: Some([0.0, 0.0, 10.0]),
        admin: false,
        account: None,
        dead: Some(false),
        health: Some(200.0),
    }
}

/// One frame of a player's game against `host`: what waits for it is taken (events by name,
/// packets into `game`), the game runs a frame, and its answers go back. What the resources and
/// the game said, for the test to read.
pub(super) fn game_frame(
    host: &mut Host,
    game: &mut romevi_script::ingame::Runner,
    at: u64,
) -> (Vec<Event>, Vec<String>) {
    use romevi_session::packet::{Keys, ToClient, ToServer};
    let mut said: Vec<String> = host.runtime.errors.drain(..).collect();
    host.outgoing();
    let mut events: Vec<Event> = host
        .queues
        .get_mut(&1)
        .map(|queue| {
            queue
                .drain(..)
                .map(|order| crate::heard::as_event(&order))
                .collect()
        })
        .unwrap_or_default();
    // What the scripts reported, as events of their name.
    events.extend(
        seen_named(host)
            .into_iter()
            .map(|(name, values)| Event::new(&name, values).unwrap()),
    );
    for line in romevi_session::packet::lines(&host.pull(1)) {
        match ToClient::decode(line).unwrap() {
            ToClient::Define {
                resource,
                function,
                compatible,
            } => game.define(&resource, &function, compatible),
            ToClient::Forget { resource } => game.forget(&resource),
            ToClient::Run {
                resource,
                task,
                function,
                args,
            } => game.run(&resource, task, &function, args),
            ToClient::Send {
                resource,
                task,
                data,
            } => game.send(&resource, task, data),
            ToClient::Cancel { resource, task } => game.cancel(&resource, task),
            _ => {}
        }
    }
    game.frame(
        std::time::Duration::from_millis(at),
        Keys::default(),
        std::time::Duration::from_millis(50),
    );
    let turn = game.take();
    said.extend(turn.errors.iter().map(|error| format!("game: {error}")));
    let answers: Vec<u8> = turn
        .packets
        .iter()
        .map(|answer: &ToServer| answer.encode().unwrap())
        .collect::<Vec<_>>()
        .join(&b'\n');
    if !answers.is_empty() {
        host.push(1, &answers).unwrap();
    }
    said.extend(host.runtime.errors.drain(..));
    (events, said)
}
