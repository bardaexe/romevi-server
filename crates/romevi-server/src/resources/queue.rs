// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The queue of what the resources are told and asked, read by their thread a turn at a time.
//!
//! The thread may be away for a while: a refresh of many resources, a script that runs long. The
//! queue grows meanwhile, in order, so nothing the server tells the resources is lost, and
//! putting something in never waits: no resource holds up the rest of the server. It is bounded
//! by memory alone ([`MAX_WAITING_BYTES`]). What the players' games send has bounds of its own
//! ([`GAME_WAITING`] each, and half the memory together), so games never crowd out the server's
//! own events. Stopping the resources goes before all that waits.

use super::service::Request;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

/// The most memory what waits may take, about: past it the server is past helping.
pub(super) const MAX_WAITING_BYTES: usize = 256 * 1024 * 1024;
/// Of it, the most for what the players' games sent.
const GAMES_BYTES: usize = MAX_WAITING_BYTES / 2;
/// The most requests of one player's game that wait.
pub(super) const GAME_WAITING: usize = 64;

/// A request, and what it takes up while it waits.
struct Queued {
    request: Request,
    bytes: usize,
    /// The player whose game sent it.
    game: Option<u64>,
}

/// What waits, as both ends count it.
#[derive(Default)]
struct Waiting {
    bytes: AtomicUsize,
    /// How many requests of each player's game wait.
    games: Mutex<HashMap<u64, usize>>,
    /// Someone waits for every resource to stop.
    closing: Mutex<Option<mpsc::SyncSender<()>>>,
}

impl Waiting {
    fn games(&self) -> MutexGuard<'_, HashMap<u64, usize>> {
        self.games.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn closing(&self) -> MutexGuard<'_, Option<mpsc::SyncSender<()>>> {
        self.closing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Room for `bytes` of `game`'s (none: the server's own); false when there is none.
    fn take(&self, bytes: usize, game: Option<u64>) -> bool {
        let most = match game {
            Some(_) => GAMES_BYTES,
            None => MAX_WAITING_BYTES,
        };
        let mut games = self.games();
        if game.is_some_and(|game| games.get(&game).is_some_and(|n| *n >= GAME_WAITING)) {
            return false;
        }
        if self.bytes.load(Ordering::Acquire).saturating_add(bytes) > most {
            return false;
        }
        self.bytes.fetch_add(bytes, Ordering::AcqRel);
        if let Some(game) = game {
            *games.entry(game).or_default() += 1;
        }
        true
    }

    /// The room of a request that no longer waits.
    fn give_back(&self, bytes: usize, game: Option<u64>) {
        let mut games = self.games();
        self.bytes.fetch_sub(bytes, Ordering::AcqRel);
        if let Some(game) = game
            && let Some(waiting) = games.get_mut(&game)
        {
            *waiting -= 1;
            if *waiting == 0 {
                games.remove(&game);
            }
        }
    }
}

/// Why a request was not taken; it is handed back.
pub(super) enum NotTaken {
    /// No room: its game has too many waiting, or the memory is used up.
    Full(Request),
    /// The resources' thread is gone.
    Gone(Request),
}

impl NotTaken {
    pub(super) fn request(self) -> Request {
        match self {
            NotTaken::Full(request) | NotTaken::Gone(request) => request,
        }
    }
}

/// The sending side.
#[derive(Clone)]
pub(crate) struct Queue {
    send: mpsc::Sender<Queued>,
    waiting: Arc<Waiting>,
}

/// The side the resources' thread reads.
pub(super) struct Requests {
    receive: mpsc::Receiver<Queued>,
    waiting: Arc<Waiting>,
}

/// A new queue: its two sides.
pub(super) fn queue() -> (Queue, Requests) {
    let (send, receive) = mpsc::channel();
    let waiting = Arc::new(Waiting::default());
    let sending = Queue {
        send,
        waiting: Arc::clone(&waiting),
    };
    (sending, Requests { receive, waiting })
}

impl Queue {
    /// Put `request` last. Never waits.
    pub(super) fn put(&self, request: Request) -> Result<(), NotTaken> {
        let (bytes, game) = (request.weight(), request.game());
        if !self.waiting.take(bytes, game) {
            return Err(NotTaken::Full(request));
        }
        let queued = Queued {
            request,
            bytes,
            game,
        };
        self.send.send(queued).map_err(|mpsc::SendError(back)| {
            self.waiting.give_back(back.bytes, back.game);
            NotTaken::Gone(back.request)
        })
    }

    /// Ask for every resource to stop, before all that waits; `done` hears when they did.
    pub(super) fn close(&self, done: mpsc::SyncSender<()>) {
        *self.waiting.closing() = Some(done);
    }
}

impl Requests {
    /// The next request, waited for `wait` at most; a stop asked for comes first.
    pub(super) fn next(&self, wait: Duration) -> Result<Request, mpsc::RecvTimeoutError> {
        if let Some(done) = self.waiting.closing().take() {
            return Ok(Request::Shutdown(done));
        }
        let queued = self.receive.recv_timeout(wait)?;
        self.waiting.give_back(queued.bytes, queued.game);
        Ok(queued.request)
    }
}
