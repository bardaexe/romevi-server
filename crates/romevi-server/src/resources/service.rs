// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource service's handle: the requests the rest of the server sends the thread that owns
//! the resource host (a player's frames and packets, what the server tells resources, the
//! decisions they may refuse, console lines).

pub(crate) use super::push_queue::{Behind, PushReceiver, PushSender, channel as push_channel};
use crate::{world::streets::Asked, world::vehicles::Pending};
use romevi_session::{Error, PlayerId};
use std::{
    cell::Cell,
    collections::BTreeSet,
    sync::{Arc, RwLock, mpsc},
    time::Duration,
};

/// What the owner allows of streamed assets, for the files streams' pace.
pub(crate) use super::assets::Rules as AssetRules;
/// The pace of one connection's asset downloads, for the files streams (and of its capture
/// stream's parts).
pub(crate) use super::assets::pacing::Bucket as AssetPace;
/// The recordings under way, for the capture streams: what became of a part, and the table.
pub(crate) use super::recordings::{Kept as RecordingKept, lock as lock_recordings};

use super::profiling::{ProfileStatus, Wish};
use super::queue::{NotTaken, Queue};

/// How long a caller waits for the service's answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);

thread_local! {
    /// Whether this is the resources' own thread, which cannot wait for an answer of its own.
    pub(super) static ON_THE_RESOURCES_THREAD: Cell<bool> = const { Cell::new(false) };
}

/// Where the answer to a wish about recordings goes.
pub(super) type ProfileReply = mpsc::SyncSender<Result<ProfileStatus, String>>;

/// What the resource service is asked.
pub(super) enum Request {
    /// `RESOURCES` or `UI` from a player: the seat, its connection, the frame.
    Frame(u64, u64, String, mpsc::SyncSender<Result<String, Error>>),
    /// A player's push stream opened, on that connection.
    Listen(u64, u64, PushSender),
    /// `PUSH`: packets from a player's game.
    Push(u64, u64, Vec<u8>, mpsc::SyncSender<Result<Vec<u8>, Error>>),
    /// What the server tells resources on its own: each with the player it concerns.
    Events(Vec<(u64, romevi_session::resource::Event)>),
    /// A decision resources may refuse.
    Decide(Pending),
    /// A game's street proposals.
    Street(Asked),
    /// A change a game made to its own money.
    Money(crate::world::money::Proposal),
    /// Rounds a game's own world gave its player.
    Ammo(crate::world::ammo::Gain),
    /// Damage to players the referee took, before it is dealt.
    Harms(Vec<crate::world::decisions::Harm>),
    /// A flag of the anti-cheat: `AntiCheat.OnFlag`, then what the owner set.
    Flagged(crate::guard::flagged::Flagged),
    /// A street event a player's game began.
    Event(crate::world::rules::events::EventAsked),
    /// A player connecting, by arrival number: `Player.OnConnecting`.
    Arrive(u64),
    /// A notice for a player's game, or everyone's: the player, the title, the text.
    Tell(Option<u64>, String, String),
    /// A console line.
    Console(String),
    /// A console line from elsewhere than the server's window, and who waits for what it says.
    Operate(String, mpsc::SyncSender<Operated>),
    /// The resources' database answered: a thread that waits for it goes on in the next turn.
    Answered,
    /// A recording of the resources' functions, to start or to end.
    Profile(Wish, ProfileReply),
    /// Stop every resource, then answer.
    Shutdown(mpsc::SyncSender<()>),
}

/// What a console line said, run for somebody elsewhere ([`Request::Operate`]).
pub(crate) struct Operated {
    /// The resources did not refuse it.
    pub(crate) ok: bool,
    pub(crate) heard: crate::log::heard::Heard,
}

impl Request {
    /// About how much memory it takes up while it waits.
    pub(super) fn weight(&self) -> usize {
        let held = match self {
            Request::Push(_, _, bytes, _) => bytes.len(),
            Request::Frame(_, _, frame, _) => frame.len(),
            Request::Console(line) | Request::Operate(line, _) => line.len(),
            Request::Tell(_, title, text) => title.len() + text.len(),
            Request::Events(events) => events.iter().map(|(_, event)| event_weight(event)).sum(),
            Request::Street(asked) => size_of_val(asked.proposals.as_slice()),
            Request::Harms(harms) => size_of_val(harms.as_slice()),
            _ => 0,
        };
        size_of::<Request>() + held
    }

    /// The player whose game sent it, when a game did and may send it again.
    pub(super) fn game(&self) -> Option<u64> {
        match self {
            Request::Frame(player, ..) | Request::Push(player, ..) => Some(*player),
            _ => None,
        }
    }
}

/// About how much memory an event takes up.
fn event_weight(event: &romevi_session::resource::Event) -> usize {
    let args: usize = event.args.iter().map(value_weight).sum();
    size_of_val(event) + event.name.len() + args
}

/// About how much memory a value takes up.
fn value_weight(value: &serde_json::Value) -> usize {
    use serde_json::Value;
    let held = match value {
        Value::String(text) => text.len(),
        Value::Array(entries) => entries.iter().map(value_weight).sum(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, value)| name.len() + value_weight(value))
            .sum(),
        Value::Null | Value::Bool(_) | Value::Number(_) => 0,
    };
    size_of::<Value>() + held
}

/// The hooks other threads ask about before they queue a request (whether a join waits for
/// the resources): which of them a running resource listens to is published every turn.
pub(super) const PUBLISHED_HOOKS: &[&str] = &["Player.OnConnecting"];

/// Which of [`PUBLISHED_HOOKS`] a running resource listens to, as the service's thread last
/// published it.
#[derive(Default)]
pub(crate) struct Heard(RwLock<BTreeSet<&'static str>>);

impl Heard {
    /// What the runtime listens to now.
    pub(super) fn publish(&self, runtime: &romevi_script::Runtime) {
        let now: BTreeSet<&'static str> = PUBLISHED_HOOKS
            .iter()
            .copied()
            .filter(|hook| runtime.listens_to(hook))
            .collect();
        let mut heard = self.0.write().unwrap_or_else(|e| e.into_inner());
        if *heard != now {
            *heard = now;
        }
    }

    fn contains(&self, hook: &str) -> bool {
        self.0
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains(hook)
    }
}

/// The handle to the resource service: the sending side of its queue, and what it listens to.
pub(crate) struct Service {
    pub(super) requests: Queue,
    pub(super) heard: Arc<Heard>,
}

impl Service {
    /// Whether a running resource listens to `hook`, one of [`PUBLISHED_HOOKS`].
    pub fn listens(&self, hook: &str) -> bool {
        self.heard.contains(hook)
    }

    /// Put a connecting player to the resources. False when no more can wait.
    pub fn arrive(&self, arrival: u64) -> bool {
        self.requests.put(Request::Arrive(arrival)).is_ok()
    }

    /// Answer a player's text request (`RESOURCES`, `UI`) for the seat `id` that
    /// `connection` holds.
    pub fn frame(&self, id: PlayerId, connection: u64, frame: &str) -> Result<String, Error> {
        self.call(|reply| Request::Frame(id.get(), connection, frame.to_owned(), reply))
    }

    /// Queue a request without waiting, then wait a while for its answer.
    fn call<T>(
        &self,
        build: impl FnOnce(mpsc::SyncSender<Result<T, Error>>) -> Request,
    ) -> Result<T, Error> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.requests
            .put(build(reply))
            .map_err(|_| Error::Resource)?;
        answer
            .recv_timeout(ANSWER_WITHIN)
            .map_err(|_| Error::Resource)?
    }

    fn call_bytes(
        &self,
        build: impl FnOnce(mpsc::SyncSender<Result<Vec<u8>, Error>>) -> Request,
    ) -> Result<Vec<u8>, Error> {
        self.call(build)
    }

    /// Player `id`'s push stream opened on `connection`: it reads from `send`.
    pub fn listen(&self, id: PlayerId, connection: u64, send: PushSender) -> Result<(), Error> {
        self.requests
            .put(Request::Listen(id.get(), connection, send))
            .map_err(|_| Error::Resource)
    }

    /// Tell the resources what the server did or saw. False when no more can wait.
    pub fn events(&self, events: Vec<(u64, romevi_session::resource::Event)>) -> bool {
        events.is_empty() || self.requests.put(Request::Events(events)).is_ok()
    }

    /// Ask the resources about a decision; it is settled once they answered. False (the
    /// decision is handed back) when no more can wait.
    pub fn decide(&self, pending: Pending) -> Result<(), Pending> {
        self.requests
            .put(Request::Decide(pending))
            .map_err(NotTaken::request)
            .map_err(|request| match request {
                Request::Decide(pending) => pending,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// Ask the resources about a game's street proposals; they are settled once the resources
    /// answered. The proposals are handed back when no more can wait.
    pub(crate) fn street(&self, asked: Asked) -> Result<(), Asked> {
        self.requests
            .put(Request::Street(asked))
            .map_err(NotTaken::request)
            .map_err(|request| match request {
                Request::Street(asked) => asked,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// Ask the resources about a change a player's game made to its own money; it is settled
    /// once they answered. It is handed back when no more can wait.
    #[allow(
        dead_code,
        reason = "the players' games report their own changes later"
    )]
    pub(crate) fn money(
        &self,
        proposal: crate::world::money::Proposal,
    ) -> Result<(), crate::world::money::Proposal> {
        self.requests
            .put(Request::Money(proposal))
            .map_err(NotTaken::request)
            .map_err(|request| match request {
                Request::Money(proposal) => proposal,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// Ask the resources about rounds a game's own world gave (`Player.OnAmmoChanging`); it is
    /// settled once they answered. False when no more can wait.
    pub(crate) fn ammo(&self, gain: crate::world::ammo::Gain) -> bool {
        self.requests.put(Request::Ammo(gain)).is_ok()
    }

    /// Ask the resources whether a street event may start (`WorldEvent.OnStarting`); it is settled
    /// once they answered. False when no more can wait.
    pub(crate) fn event(&self, asked: crate::world::rules::events::EventAsked) -> bool {
        self.requests.put(Request::Event(asked)).is_ok()
    }

    /// Ask the resources about damage to players (`Player.OnDamaged`); what they allow is dealt
    /// once they answered. The harms are handed back when no more can wait.
    pub(crate) fn harms(
        &self,
        harms: Vec<crate::world::decisions::Harm>,
    ) -> Result<(), Vec<crate::world::decisions::Harm>> {
        self.requests
            .put(Request::Harms(harms))
            .map_err(NotTaken::request)
            .map_err(|request| match request {
                Request::Harms(harms) => harms,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// Tell the resources of a flag; it is dealt with after them. False when no more can wait.
    pub(crate) fn flagged(&self, flagged: crate::guard::flagged::Flagged) -> bool {
        self.requests.put(Request::Flagged(flagged)).is_ok()
    }

    /// A packet from the player's game.
    pub fn push(&self, id: PlayerId, connection: u64, packet: Vec<u8>) -> Result<(), Error> {
        self.call_bytes(|reply| Request::Push(id.get(), connection, packet, reply))
            .map(|_| ())
    }

    /// Shows `player`, or everyone, a notice of the server's own.
    pub fn tell(&self, player: Option<u64>, title: String, text: String) -> bool {
        self.requests
            .put(Request::Tell(player, title, text))
            .is_ok()
    }

    /// A console line for the resources (start, stop, kick, a resource's command...).
    pub fn console(&self, line: String) -> bool {
        self.requests.put(Request::Console(line)).is_ok()
    }

    /// [`Service::console`] for somebody elsewhere than the server's window: what it said, waiting
    /// at most `within` for it. None when no more can wait, or the resources are still busy then
    /// (the line runs all the same).
    pub(crate) fn operate(&self, line: String, within: Duration) -> Option<Operated> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.requests.put(Request::Operate(line, reply)).ok()?;
        answer.recv_timeout(within).ok()
    }

    /// Start or end a recording: what came of it, or none when the resources did not answer. For a
    /// resource (its command runs on the thread that would have to answer) it is `expected`, and the
    /// wish is carried out next.
    pub(crate) fn profile(
        &self,
        wish: Wish,
        expected: ProfileStatus,
    ) -> Option<Result<ProfileStatus, String>> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.requests.put(Request::Profile(wish, reply)).ok()?;
        if ON_THE_RESOURCES_THREAD.get() {
            return Some(Ok(expected));
        }
        answer.recv_timeout(ANSWER_WITHIN).ok()
    }

    /// Stops every resource, before all that waits in the queue, waiting at most `timeout`. False
    /// when they did not all stop in time.
    pub fn shutdown(&self, timeout: Duration) -> bool {
        let (send, receive) = mpsc::sync_channel(1);
        self.requests.close(send);
        receive.recv_timeout(timeout).is_ok()
    }
}
