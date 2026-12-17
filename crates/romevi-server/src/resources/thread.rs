// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource service's thread: its loop, a turn's requests handled one by one, and the
//! world's side of each turn around them.

use super::api::bucket;
use super::exchange::{PlayerList, apply, publish, synchronize_connections};
use super::service::Request;
use super::{hooks, host};
use crate::app::Hub;
use romevi_script::ScriptPlayer;
use romevi_session::{Error, PlayerId};
use std::{
    sync::{Weak, mpsc},
    time::{Duration, Instant},
};

/// How often the console's catalog is published when no console line asks for it sooner.
const PUBLISH_EVERY: Duration = Duration::from_secs(2);

/// The scripts' time each turn.
const TICK_BUDGET: Duration = Duration::from_millis(5);

/// How long a turn waits for its first request.
const WAIT: Duration = Duration::from_millis(10);

/// The most requests one turn handles.
const MAX_REQUESTS: usize = 32;

/// The resource service's loop: until the server is dropped or nobody can send it a request.
pub(super) fn run(world: &Weak<Hub>, mut host: host::Host, requests: &mpsc::Receiver<Request>) {
    let started = Instant::now();
    let mut entity_hooks = hooks::EntityHooks::default();
    let mut list = PlayerList::default();
    let mut published: Option<Instant> = None;
    let mut console_ran = false;
    loop {
        // Held strongly for this turn only.
        let Some(server) = world.upgrade() else {
            return;
        };
        if console_ran || published.is_none_or(|at| at.elapsed() >= PUBLISH_EVERY) {
            publish(&server, &host);
            published = Some(Instant::now());
            console_ran = false;
        }
        let players = server.world(|lobby| {
            lobby.expire(Instant::now());
            list.changed(&server, lobby)
        });
        tell_players(&mut host, players);
        synchronize_connections(&server, &mut host);
        server.close_idle_buckets(Instant::now());
        host.runtime.tick(started.elapsed(), TICK_BUDGET);
        for answer in server.profiles.take_done() {
            match &answer.unreachable {
                Some(why) => {
                    host.runtime
                        .profile_unreachable(answer.player, answer.id, why);
                }
                None => {
                    host.runtime
                        .profile_result(answer.player, answer.id, &answer.profile);
                }
            }
        }
        let mut batch = Vec::new();
        match requests.recv_timeout(WAIT) {
            Ok(request) => batch.push(request),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        while batch.len() < MAX_REQUESTS {
            match requests.try_recv() {
                Ok(request) => batch.push(request),
                Err(_) => break,
            }
        }
        if serve(&server, &mut host, (&mut entity_hooks, &mut list), batch) {
            console_ran = true;
        }
        host.ui_maintain(Instant::now());
        apply(&server, &mut host);
    }
}

/// Tell the host the players, when they changed.
fn tell_players(host: &mut host::Host, players: Option<Vec<ScriptPlayer>>) {
    if let Some(players) = players {
        host.players(players);
    }
}

/// A turn's requests, one by one; true when one was a console line. The players are read once
/// for them all (a JOIN or RESUME may have happened while the thread waited), and again only
/// after a request whose resources changed the world.
pub(super) fn serve(
    server: &Hub,
    host: &mut host::Host,
    (entity_hooks, list): (&mut hooks::EntityHooks, &mut PlayerList),
    batch: Vec<Request>,
) -> bool {
    let mut console_ran = false;
    let mut current = false;
    for request in batch {
        if !current {
            tell_players(host, server.world(|lobby| list.changed(server, lobby)));
            current = true;
        }
        synchronize_connections(server, host);
        if handle(server, host, entity_hooks, request) {
            console_ran = true;
        }
        if apply(server, host) {
            // Its actions may have moved, hurt or removed a player.
            current = false;
        }
    }
    console_ran
}

/// One request of the service; true when it was a console line (the console's catalog is
/// published on the next turn).
fn handle(
    server: &Hub,
    host: &mut host::Host,
    entity_hooks: &mut hooks::EntityHooks,
    request: Request,
) -> bool {
    match request {
        Request::Frame(id, connection, frame, reply) => {
            answer_frame(server, host, (id, connection), &frame, &reply);
        }
        Request::Listen(id, connection, sender) => {
            // Otherwise the sender is dropped, which ends the stream at once.
            if seated(server, id, connection) {
                host.connection(id, connection);
                host.listen(id, connection, sender);
            }
        }
        Request::Push(id, connection, bytes, reply) => {
            answer_push(server, host, (id, connection), &bytes, &reply);
        }
        Request::Events(events) => tell_events(server, host, entity_hooks, events),
        Request::Decide(pending) => {
            let allowed = entity_hooks.asked(
                &mut host.runtime,
                Some(server),
                &pending.event(),
                pending.player().get(),
            );
            server.settle(pending, !allowed);
        }
        Request::Street(asked) => ask_street(server, host, asked),
        Request::Money(proposal) => {
            let allowed = host.money_asked(&proposal);
            let _ = server.settle_money(proposal, !allowed);
        }
        Request::Console(line) => {
            run_console(host, &line);
            return true;
        }
        Request::Shutdown(done) => {
            host.stop_all();
            publish(server, host);
            let _ = done.send(());
        }
    }
    false
}

/// A player's text request, answered when their seat holds on that connection.
fn answer_frame(
    server: &Hub,
    host: &mut host::Host,
    (id, connection): (u64, u64),
    frame: &str,
    reply: &mpsc::SyncSender<Result<String, Error>>,
) {
    let answer = if seated(server, id, connection) {
        host.connection(id, connection);
        host.frame(frame)
    } else {
        Err(Error::Key)
    };
    if reply.send(answer).is_err() {
        debug!("resource", "a player's request timed out before its answer");
    }
}

/// A packet from a player's page, taken when their seat holds on that connection.
fn answer_push(
    server: &Hub,
    host: &mut host::Host,
    (id, connection): (u64, u64),
    bytes: &[u8],
    reply: &mpsc::SyncSender<Result<Vec<u8>, Error>>,
) {
    let answer = if seated(server, id, connection) {
        host.connection(id, connection);
        host.push(id, bytes).map(|()| Vec::new())
    } else {
        Err(Error::Key)
    };
    if reply.send(answer).is_err() {
        debug!("nui", "a player's packet timed out before its answer");
    }
}

/// What happened in the world, told to the resources' hooks.
fn tell_events(
    server: &Hub,
    host: &mut host::Host,
    entity_hooks: &mut hooks::EntityHooks,
    events: Vec<(u64, romevi_session::resource::Event)>,
) {
    for (source, event) in events {
        host.lifecycle(&event, source);
        bucket::hooks(&mut host.runtime, &event);
        entity_hooks.told(&mut host.runtime, Some(server), &event, source);
    }
}

/// The street proposals of a player, each refused when a resource answers false.
fn ask_street(server: &Hub, host: &mut host::Host, asked: crate::world::streets::Asked) {
    let mut refused = std::collections::BTreeSet::new();
    if host.street_heard() {
        for (reference, event) in server.world(|world| world.street_events(&asked)) {
            if host.street(&event, asked.player.get()) {
                refused.insert(reference);
            }
        }
    }
    server.settle_street(asked, &refused);
}

/// A console line for the resources; a refusal is logged with the command's usage.
fn run_console(host: &mut host::Host, line: &str) {
    if let Err(error) = host.console(line) {
        match error
            .downcast_ref::<romevi_script::mlua::Error>()
            .and_then(romevi_script::refusal)
        {
            Some(usage) => warn!("command", "{usage}"),
            None => error!("command", "{line}: {error:#}"),
        }
    }
}

/// Whether `connection` holds player `id`'s seat, and the seat has not left.
fn seated(server: &Hub, id: u64, connection: u64) -> bool {
    server.world(|lobby| {
        lobby
            .seats
            .get(&PlayerId::new(id))
            .is_some_and(|seat| seat.connection == connection && seat.left.is_none())
    })
}
