// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::{Server, Shared};
use romevi_script::ScriptPlayer;
use romevi_session::{Error, PlayerId};
use std::{
    path::PathBuf,
    sync::{Arc, Weak, mpsc},
    thread,
    time::{Duration, Instant},
};
mod buckets;
mod catalog; // B-f stub
pub use catalog::Assets;
pub(crate) use catalog::is_category;
mod entity_api;
#[cfg(test)]
mod entity_tests;
mod entry; // B-f stub
#[cfg(test)]
mod examples_tests;
mod host;
pub(crate) use host::Outgoing;
mod players;
mod storage;
#[cfg(test)] // B-f stub
mod streams_tests;
#[cfg(test)]
mod tests; // B-f stub
mod ui_api;
#[cfg(test)]
mod ui_tests;
/// Start each resource of `names` in `root` alone, as the server starts resources, with `world`'s
/// entity functions; tick it once and stop it (`crate::surface::start_scripts`). For each, none
/// when it started, ran its first tick and stopped without an error, or what went wrong.
pub(crate) fn try_resources(
    root: PathBuf,
    database: PathBuf,
    world: Weak<Shared>,
    names: &[String],
) -> anyhow::Result<Vec<Option<String>>> {
    let mut host = host::Host::with_assets(root, database, Vec::new(), Assets::new(), Some(world))?;
    let mut results = Vec::with_capacity(names.len());
    for (at, name) in names.iter().enumerate() {
        host.runtime.errors.clear();
        if let Err(error) = host.console(&format!("start {name}")) {
            results.push(Some(format!("{error:#}")));
            continue;
        }
        // A top level that waits goes on in the next tick.
        let now = Duration::from_secs(at as u64 + 1);
        host.runtime.tick(now, Duration::from_millis(100));
        host.outgoing();
        let stopped = host.console(&format!("stop {name}"));
        let mut errors: Vec<String> = host.runtime.errors.drain(..).collect();
        if let Err(error) = stopped {
            errors.push(format!("{error:#}"));
        }
        results.push((!errors.is_empty()).then(|| errors.join("\n")));
    }
    Ok(results)
}

/// What a server script sees (`crate::surface`): the globals of the resource `probe` in `root`,
/// started as the server starts resources, with `world`'s entity functions, and the classes its
/// class helper recorded.
pub(crate) fn surface(
    root: PathBuf,
    database: PathBuf,
    world: Weak<Shared>,
) -> anyhow::Result<(
    Vec<romevi_script::surface::Global>,
    Vec<romevi_script::surface::ClassRecord>,
)> {
    let probe = romevi_script::surface::PROBE.to_owned();
    let mut host = host::Host::with_assets(
        root,
        database,
        vec![probe.clone()],
        Assets::new(),
        Some(world),
    )?;
    if let Some((_, why)) = host.failed.first() {
        anyhow::bail!("the probe resource did not start: {why}");
    }
    let globals = host
        .runtime
        .surface(&probe)
        .ok_or_else(|| anyhow::anyhow!("the probe resource is not running"))?
        .map_err(|error| anyhow::anyhow!("{error}"));
    let classes = host
        .runtime
        .records(&probe)
        .ok_or_else(|| anyhow::anyhow!("the probe resource is not running"))?
        .map_err(|error| anyhow::anyhow!("{error}"));
    host.stop_all();
    Ok((globals?, classes?))
}

enum Request { Push(u64, u64, Vec<u8>, mpsc::SyncSender<Result<Vec<u8>, Error>>), Events(Vec<(u64, romevi_session::resource::Event)>), Decide(crate::driving::Pending), Street(crate::streets::Asked), Money(crate::money::Proposal), Console(String), Shutdown(mpsc::SyncSender<()>) } // B-f §1.1 Request
pub(crate) struct Service(mpsc::SyncSender<Request>); // B-f §1.2 Service
impl Service { // B-f stub
    pub fn frame(&self, id: PlayerId, connection: u64, frame: &str) -> Result<String, Error> { todo!("B-f §1.3 frame") }
    fn call_bytes(&self, build: impl FnOnce(mpsc::SyncSender<Result<Vec<u8>, Error>>) -> Request) -> Result<Vec<u8>, Error> { todo!("B-f §1.4 call_bytes") }
    pub fn listen(&self, id: PlayerId, connection: u64, send: mpsc::Sender<Outgoing>) -> Result<(), Error> { todo!("B-f §1.5 listen") }

    /// Tell the resources what the server did or saw. False when their queue is full.
    pub fn events(&self, events: Vec<(u64, romevi_session::resource::Event)>) -> bool {
        events.is_empty() || self.0.try_send(Request::Events(events)).is_ok()
    }

    /// Ask the resources about a decision; it is settled once they answered. False (the
    /// decision is handed back) when their queue is full.
    pub fn decide(&self, pending: crate::driving::Pending) -> Result<(), crate::driving::Pending> {
        self.0
            .try_send(Request::Decide(pending))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(Request::Decide(pending))
                | mpsc::TrySendError::Disconnected(Request::Decide(pending)) => pending,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// Ask the resources about a game's street proposals; they are settled once the resources
    /// answered. The proposals are handed back when the resources' queue is full.
    pub(crate) fn street(&self, asked: crate::streets::Asked) -> Result<(), crate::streets::Asked> {
        self.0
            .try_send(Request::Street(asked))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(Request::Street(asked))
                | mpsc::TrySendError::Disconnected(Request::Street(asked)) => asked,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// Ask the resources about a change a player's game made to its own money; it is settled
    /// once they answered. It is handed back when the resources' queue is full.
    #[allow(
        dead_code,
        reason = "the players' games report their own changes later"
    )]
    pub(crate) fn money(
        &self,
        proposal: crate::money::Proposal,
    ) -> Result<(), crate::money::Proposal> {
        self.0
            .try_send(Request::Money(proposal))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(Request::Money(proposal))
                | mpsc::TrySendError::Disconnected(Request::Money(proposal)) => proposal,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// A packet from the player's game.
    pub fn push(&self, id: PlayerId, connection: u64, packet: Vec<u8>) -> Result<(), Error> {
        self.call_bytes(|reply| Request::Push(id.get(), connection, packet, reply))
            .map(|_| ())
    }

    /// A console line for the resources (start, stop, kick, a resource's command...).
    pub fn console(&self, line: String) -> bool {
        self.0.try_send(Request::Console(line)).is_ok()
    }

    /// Stops every resource, waiting at most `timeout`. False when they did not all stop in time.
    pub fn shutdown(&self, timeout: Duration) -> bool {
        let (send, receive) = mpsc::sync_channel(1);
        send_within(&self.0, Request::Shutdown(send), timeout)
            && receive.recv_timeout(timeout).is_ok()
    }
}

fn send_within(send: &mpsc::SyncSender<Request>, request: Request, timeout: Duration) -> bool { todo!("B-f §1.6 send_within") }
impl Server { // B-f stub
    pub fn set_resource_list(&self, root: PathBuf, database: PathBuf, starts: Vec<String>) -> anyhow::Result<()> { todo!("B-f §1.7 set_resource_list") }
    pub fn set_resources_with_assets(&self, root: PathBuf, database: PathBuf, starts: Vec<String>, assets: Assets) -> anyhow::Result<()> { todo!("B-f §1.8 set_resources_with_assets") }
    pub fn resource_console_from(&self, input: impl std::io::BufRead + Send + 'static) -> std::io::Result<()> { todo!("B-f §1.9 resource_console_from") }
} // B-f stub
/// Resources and their commands, for the console.
fn publish(server: &Shared, host: &host::Host) {
    let (resources, categories) = host.states();
    let catalog = crate::console::Catalog {
        resources,
        categories,
        commands: host.runtime.commands(),
    };
    if let Ok(mut slot) = server.console.write() {
        *slot = catalog;
    }
}
fn script_players(server: &Shared, lobby: &crate::Lobby) -> Vec<ScriptPlayer> { todo!("B-f §1.12 script_players") }
