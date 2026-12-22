// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource service's handle: the requests the rest of the server sends the thread that owns
//! the resource host (a player's frames and packets, what the server tells resources, the
//! decisions they may refuse, console lines).

use super::Outgoing;
use crate::{world::streets::Asked, world::vehicles::Pending};
use romevi_session::{Error, PlayerId};
use std::{
    collections::BTreeSet,
    sync::{Arc, RwLock, mpsc},
    thread,
    time::{Duration, Instant},
};

/// What the owner allows of streamed assets, for the files streams' pace.
pub(crate) use super::assets::Rules as AssetRules;
/// The pace of one connection's asset downloads, for the files streams.
pub(crate) use super::assets::pacing::Bucket as AssetPace;

/// How many requests wait for the resource service at most.
pub(super) const QUEUE: usize = 128;

/// How long a caller waits for the service's answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(2);

/// How long `send_within` waits between two tries.
const RETRY: Duration = Duration::from_millis(5);

/// What the resource service is asked.
pub(super) enum Request {
    /// `RESOURCES` or `UI` from a player: the seat, its connection, the frame.
    Frame(u64, u64, String, mpsc::SyncSender<Result<String, Error>>),
    /// A player's push stream opened, on that connection.
    Listen(u64, u64, mpsc::Sender<Outgoing>),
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
    /// A player connecting, by arrival number: `Player.OnConnecting`.
    Arrive(u64),
    /// A console line.
    Console(String),
    /// Stop every resource, then answer.
    Shutdown(mpsc::SyncSender<()>),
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
    pub(super) requests: mpsc::SyncSender<Request>,
    pub(super) heard: Arc<Heard>,
}

impl Service {
    /// Whether a running resource listens to `hook`, one of [`PUBLISHED_HOOKS`].
    pub fn listens(&self, hook: &str) -> bool {
        self.heard.contains(hook)
    }

    /// Put a connecting player to the resources. False when their queue is full.
    pub fn arrive(&self, arrival: u64) -> bool {
        self.requests.try_send(Request::Arrive(arrival)).is_ok()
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
            .try_send(build(reply))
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
    pub fn listen(
        &self,
        id: PlayerId,
        connection: u64,
        send: mpsc::Sender<Outgoing>,
    ) -> Result<(), Error> {
        self.requests
            .try_send(Request::Listen(id.get(), connection, send))
            .map_err(|_| Error::Resource)
    }

    /// Tell the resources what the server did or saw. False when their queue is full.
    pub fn events(&self, events: Vec<(u64, romevi_session::resource::Event)>) -> bool {
        events.is_empty() || self.requests.try_send(Request::Events(events)).is_ok()
    }

    /// Ask the resources about a decision; it is settled once they answered. False (the
    /// decision is handed back) when their queue is full.
    pub fn decide(&self, pending: Pending) -> Result<(), Pending> {
        self.requests
            .try_send(Request::Decide(pending))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(Request::Decide(pending))
                | mpsc::TrySendError::Disconnected(Request::Decide(pending)) => pending,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// Ask the resources about a game's street proposals; they are settled once the resources
    /// answered. The proposals are handed back when the resources' queue is full.
    pub(crate) fn street(&self, asked: Asked) -> Result<(), Asked> {
        self.requests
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
        proposal: crate::world::money::Proposal,
    ) -> Result<(), crate::world::money::Proposal> {
        self.requests
            .try_send(Request::Money(proposal))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(Request::Money(proposal))
                | mpsc::TrySendError::Disconnected(Request::Money(proposal)) => proposal,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// Ask the resources about rounds a game's own world gave (`Player.OnAmmoChanging`); it is
    /// settled once they answered. False when their queue is full.
    pub(crate) fn ammo(&self, gain: crate::world::ammo::Gain) -> bool {
        self.requests.try_send(Request::Ammo(gain)).is_ok()
    }

    /// Ask the resources about damage to players (`Player.OnDamaged`); what they allow is dealt
    /// once they answered. The harms are handed back when the resources' queue is full.
    pub(crate) fn harms(
        &self,
        harms: Vec<crate::world::decisions::Harm>,
    ) -> Result<(), Vec<crate::world::decisions::Harm>> {
        self.requests
            .try_send(Request::Harms(harms))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(Request::Harms(harms))
                | mpsc::TrySendError::Disconnected(Request::Harms(harms)) => harms,
                _ => unreachable!("the request sent is handed back"),
            })
    }

    /// Tell the resources of a flag; it is dealt with after them. False when their queue is full.
    pub(crate) fn flagged(&self, flagged: crate::guard::flagged::Flagged) -> bool {
        self.requests.try_send(Request::Flagged(flagged)).is_ok()
    }

    /// A packet from the player's game.
    pub fn push(&self, id: PlayerId, connection: u64, packet: Vec<u8>) -> Result<(), Error> {
        self.call_bytes(|reply| Request::Push(id.get(), connection, packet, reply))
            .map(|_| ())
    }

    /// A console line for the resources (start, stop, kick, a resource's command...).
    pub fn console(&self, line: String) -> bool {
        self.requests.try_send(Request::Console(line)).is_ok()
    }

    /// Stops every resource, waiting at most `timeout`. False when they did not all stop in time.
    pub fn shutdown(&self, timeout: Duration) -> bool {
        let (send, receive) = mpsc::sync_channel(1);
        send_within(&self.requests, Request::Shutdown(send), timeout)
            && receive.recv_timeout(timeout).is_ok()
    }
}

/// Queue `request`, trying again until `timeout` passed: false when the service is gone or its
/// queue stayed full.
fn send_within(send: &mpsc::SyncSender<Request>, request: Request, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let mut request = request;
    loop {
        match send.try_send(request) {
            Ok(()) => return true,
            Err(mpsc::TrySendError::Disconnected(_)) => return false,
            Err(mpsc::TrySendError::Full(back)) => {
                if Instant::now() >= deadline {
                    return false;
                }
                request = back;
                // The service empties its queue every few milliseconds.
                thread::sleep(RETRY);
            }
        }
    }
}
