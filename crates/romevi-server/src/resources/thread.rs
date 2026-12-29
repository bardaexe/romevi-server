// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource service's thread: its loop, a turn's requests handled one by one, and the
//! world's side of each turn around them.

use super::api::{arrival, bucket, entity, voice, worldevent};
use super::exchange::{PlayerList, Seen, apply, publish, respawn};
use super::profiling::Wish;
use super::queue::Requests;
use super::service::{Heard, Operated, ProfileReply, Request};
use super::{hooks, host};
use crate::app::Hub;
use crate::world::rules::events::EventAsked;
use romevi_session::Error;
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
pub(super) fn run(world: &Weak<Hub>, mut host: host::Host, (requests, heard): (&Requests, &Heard)) {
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
        let began = Instant::now();
        if console_ran || published.is_none_or(|at| at.elapsed() >= PUBLISH_EVERY) {
            publish(&server, &host);
            published = Some(Instant::now());
            console_ran = false;
        }
        let mut seen = server.world(|lobby| {
            let now = Instant::now();
            if lobby.expiry_due(now) {
                lobby.expire(now);
            }
            Seen::read(&server, lobby, &mut list)
        });
        seen.tell(&mut host);
        server.close_idle_buckets(Instant::now());
        server.run_weather_plans(Instant::now());
        server.follow_main_sky();
        server.follow_money();
        let quiet = server.voice_quiet(Instant::now());
        tell_events(&server, &mut host, &mut entity_hooks, quiet);
        host.runtime.tick(started.elapsed(), TICK_BUDGET);
        // Before the roster is read again: an arrival let in is heard before its join.
        arrival::endings(&mut host.runtime, &server);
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
        server.load.scripts.worked(began, Instant::now());
        let mut batch = Vec::new();
        match requests.next(WAIT) {
            Ok(request) => batch.push(request),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        let began = Instant::now();
        while batch.len() < MAX_REQUESTS {
            match requests.next(Duration::ZERO) {
                Ok(request) => batch.push(request),
                Err(_) => break,
            }
        }
        let lists = (&mut entity_hooks, &mut list);
        if serve(&server, &mut host, lists, (Some(seen), batch)) {
            console_ran = true;
        }
        finish(&server, &mut host);
        host.turn_ended(&server, Instant::now());
        heard.publish(&host.runtime);
        server.load.scripts.worked(began, Instant::now());
    }
}

/// A turn's end, after its requests: what is due by time, and what the scripts asked for.
fn finish(server: &Hub, host: &mut host::Host) {
    host.ui_maintain(Instant::now());
    host.look_maintain(Instant::now());
    host.unspawned_maintain(Instant::now());
    host.sky_maintain(Instant::now());
    host.mods_maintain(Instant::now());
    host.marks_maintain(Instant::now());
    host.particles_maintain(Instant::now());
    host.sight_maintain(Instant::now());
    host.models_maintain(Instant::now());
    host.recordings_maintain(Instant::now());
    server.arrivals_maintain(Instant::now());
    server.personal_vehicles_maintain(Instant::now());
    apply(server, host);
    respawn(server, host);
}

/// A turn's requests, one by one; true when one was a console line. `seen` is what the turn
/// read of the players and the seats; before each request they are read again, under one lock,
/// only when something they show changed since (a JOIN or RESUME while the thread waited, a
/// resource's change in an earlier request, another thread's), which is checked without the lock.
pub(super) fn serve(
    server: &Hub,
    host: &mut host::Host,
    (entity_hooks, list): (&mut hooks::EntityHooks, &mut PlayerList),
    (mut seen, batch): (Option<Seen>, Vec<Request>),
) -> bool {
    let mut console_ran = false;
    for request in batch {
        if !list.current(server) {
            seen = None;
        }
        let current = seen.get_or_insert_with(|| {
            let mut fresh = server.world(|lobby| Seen::read(server, lobby, list));
            fresh.tell(host);
            fresh
        });
        let request = match request {
            Request::Operate(line, reply) => {
                let _ = reply.try_send(operate(server, host, &line));
                console_ran = true;
                continue;
            }
            other => other,
        };
        if handle(server, host, entity_hooks, (request, current)) {
            console_ran = true;
        }
        arrival::endings(&mut host.runtime, server);
        apply(server, host);
    }
    console_ran
}

/// One request of the service; true when it was a console line (the console's catalog is
/// published on the next turn).
fn handle(
    server: &Hub,
    host: &mut host::Host,
    entity_hooks: &mut hooks::EntityHooks,
    (request, seen): (Request, &Seen),
) -> bool {
    match request {
        Request::Frame(id, connection, frame, reply) => {
            answer_frame(seen, host, (id, connection), &frame, &reply);
        }
        Request::Listen(id, connection, sender) => {
            // Otherwise the sender is dropped, which ends the stream at once.
            if seen.seated(id, connection) {
                host.connection(id, connection);
                host.listen(id, connection, sender);
            }
        }
        Request::Push(id, connection, bytes, reply) => {
            answer_push(seen, host, (id, connection), &bytes, &reply);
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
            let answer = host.money_asked(&proposal);
            let _ = server.settle_money(proposal, answer);
        }
        Request::Ammo(gain) => {
            let agreed = crate::resources::api::player::ammo::asked(&mut host.runtime, gain);
            server.settle_gain(gain, agreed);
        }
        Request::Harms(harms) => {
            let allowed = harms
                .into_iter()
                .filter(|harm| host.harm_allowed(server, harm))
                .collect();
            server.settle_harms(allowed);
        }
        Request::Flagged(flagged) => {
            host.flagged(&flagged);
            server.deal_with(&flagged);
        }
        Request::Event(asked) => start_event(server, host, asked),
        Request::Arrive(id) => arrival::connecting(&mut host.runtime, server, id),
        Request::Tell(player, title, text) => host.tell(player, &title, &text),
        Request::Console(line) => {
            run_console(host, &line);
            return true;
        }
        // Answered with what follows it (`serve`).
        Request::Operate(..) => {}
        // The turn it began is all it is for.
        Request::Answered => {}
        Request::Profile(wish, reply) => profile(server, host, wish, &reply),
        Request::Shutdown(done) => {
            shut_down(server, host);
            let _ = done.send(());
        }
    }
    false
}

/// A game's world event about to start: the resources may refuse it.
fn start_event(server: &Hub, host: &mut host::Host, asked: EventAsked) {
    let allowed = server
        .event_named(asked.id)
        .is_some_and(|event| worldevent::starting(&mut host.runtime, &event, asked.player.get()));
    server.settle_event(asked.id, allowed);
}

/// A recording started or ended, and what came of it told.
fn profile(server: &Hub, host: &mut host::Host, wish: Wish, reply: &ProfileReply) {
    let answer = reply.send(host.profile_wish(server, wish, Instant::now()));
    // A resource asked, and did not wait for it.
    if let Err(mpsc::SendError(Err(why))) = answer {
        warn!("resource", "profiler: {why}");
    }
}

/// Every resource stops, dependants first, and what their stop handlers asked for is carried out
/// and what failed in them is logged: the server closes as soon as this returns, and no turn
/// follows to do it. It goes out before the resources are published as gone, so their pages
/// still hear their last messages.
pub(super) fn shut_down(server: &Hub, host: &mut host::Host) {
    host.stop_all();
    apply(server, host);
    server.close_personal_vehicles();
    publish(server, host);
}

/// A player's text request, answered when their seat holds on that connection.
fn answer_frame(
    seen: &Seen,
    host: &mut host::Host,
    (id, connection): (u64, u64),
    frame: &str,
    reply: &mpsc::SyncSender<Result<String, Error>>,
) {
    let answer = if seen.seated(id, connection) {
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
    seen: &Seen,
    host: &mut host::Host,
    (id, connection): (u64, u64),
    bytes: &[u8],
    reply: &mpsc::SyncSender<Result<Vec<u8>, Error>>,
) {
    let answer = if seen.seated(id, connection) {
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
pub(super) fn tell_events(
    server: &Hub,
    host: &mut host::Host,
    entity_hooks: &mut hooks::EntityHooks,
    events: Vec<(u64, romevi_session::resource::Event)>,
) {
    for (source, event) in events {
        host.lifecycle(&event, source);
        bucket::hooks(&mut host.runtime, &event);
        voice::hooks(&mut host.runtime, &event);
        worldevent::hooks(&mut host.runtime, &event);
        entity_hooks.told(&mut host.runtime, Some(server), &event, source);
        entity::data::told(&host.entity_data, &event);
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
/// False when it was refused.
pub(super) fn run_console(host: &mut host::Host, line: &str) -> bool {
    let Err(error) = host.console(line) else {
        return true;
    };
    match error
        .downcast_ref::<romevi_script::mlua::Error>()
        .and_then(romevi_script::refusal)
    {
        Some(usage) => warn!("command", "{usage}"),
        None => error!("command", "{line}: {error:#}"),
    }
    false
}

/// A console line for somebody elsewhere than the server's window: run and carried out, with all
/// the log says of it meanwhile. What a command says later is in the log alone.
fn operate(server: &Hub, host: &mut host::Host, line: &str) -> Operated {
    let (ok, heard) = crate::log::heard::listen(crate::log::Level::Info, || {
        let ok = run_console(host, line);
        arrival::endings(&mut host.runtime, server);
        apply(server, host);
        ok
    });
    Operated { ok, heard }
}
