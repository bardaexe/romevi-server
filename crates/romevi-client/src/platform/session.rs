// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game's frame and the session thread share: the local player's pose, the other players
//! and entities near it, whether the game is in the server's world, and the session's status.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LockResult, Mutex, MutexGuard};
use std::time::Instant;

use romevi_session::entity::{EntityId, Shared};
use romevi_session::packet::ToServer;
use romevi_session::remote::{Remotes, SharedClock};
use romevi_session::{PlayerId, Snapshot, Transform};

use super::server_watch::ServerWatch;

mod shared_clock;

/// Milliseconds since the client started: the clock interpolation runs on.
pub(crate) fn clock() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Connecting,
    /// A resource of the server holds the join (a check, a queue): its words, and its bar in
    /// percent.
    Held {
        message: String,
        progress: Option<u8>,
    },
    Online {
        player: u64,
    },
    /// Not playing, and why, in words for the player.
    Offline(String),
}

#[derive(Default)]
pub(crate) struct State {
    pose: Option<Transform>,
    /// Who is on the server.
    pub(crate) roster: Option<Snapshot>,
    /// The players near this one, as the server's views gave them.
    pub(crate) remotes: Remotes,
    /// The server's clock as scripts in this game read it (`Timer.ServerNow`).
    shared_clock: SharedClock,
    /// The server let this game into its world (it reported free roam there).
    in_world: bool,
    status: Option<Status>,
    /// The game's story is ended: the server may put the player in its world.
    free_roam: bool,
    /// Free roam cannot be reached in this game, and why.
    free_roam_failed: Option<String>,
    /// The game is ending itself: what to tell the server before leaving.
    ending: Option<ToServer>,
    /// The player leaves for another server.
    goes_on: bool,
}

/// What one frame reads of the session, taken under one lock at the top of the frame
/// (`crate::frame::schedule`): each field is what its getter would give.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FrameView {
    /// As [`Session::status`].
    pub(crate) status: Status,
    /// This player's server id, while the status is online.
    pub(crate) me: Option<PlayerId>,
    /// As [`Session::in_world`].
    pub(crate) in_world: bool,
    /// The shared entities near this player, where they are shown now.
    pub(crate) entities: Vec<Shared>,
    /// As [`Session::others`].
    pub(crate) others: Vec<(PlayerId, Transform)>,
    /// The server's clock now, in its milliseconds (wrapping), as the views let this game
    /// reckon it: the same on every game of the server. None before the first view.
    pub(crate) server_clock: Option<u32>,
    /// The server's clock as scripts read it: [`FrameView::server_clock`] later by half the
    /// line's shortest round trip, never running backwards. None before the first view.
    pub(crate) shared_clock: Option<u32>,
}

/// What the game tick and the session thread share.
#[derive(Clone, Default)]
pub struct Session {
    pub(crate) state: Arc<Mutex<State>>,
    pub(crate) stop: Arc<AtomicBool>,
    /// The session's thread has ended: everything it ran is finished and its lease given back.
    pub(crate) ended: Arc<AtomicBool>,
    /// The server let the player in once.
    pub(crate) entered: Arc<AtomicBool>,
    /// Whether the server is still heard from.
    pub(crate) watch: Arc<ServerWatch>,
}

impl Session {
    /// The local player's latest state, from the frame tick.
    pub fn publish(&self, pose: Option<Transform>) {
        if let Ok(mut state) = self.lock() {
            state.pose = pose;
        }
    }

    /// Whether the game's story is ended (the frame tick's free roam).
    pub fn free_roam(&self, isolated: bool) {
        if let Ok(mut state) = self.lock() {
            state.free_roam = isolated;
        }
    }

    /// Free roam cannot be reached: leave the server with `reason`.
    pub fn free_roam_failed(&self, reason: String) {
        if let Ok(mut state) = self.lock() {
            state.free_roam_failed = Some(reason);
        }
    }

    /// The session's state, locked. Every method takes it here, so a test can count the locks.
    fn lock(&self) -> LockResult<MutexGuard<'_, State>> {
        #[cfg(test)]
        tests::LOCKS.with(|locks| locks.set(locks.get() + 1));
        self.state.lock()
    }

    /// What this frame reads of the session, under one lock: every step of the frame sees the
    /// same status, the same answer to whether the game is in the server's world, and the
    /// entities and players near this one where they are shown now (interpolated).
    pub(crate) fn frame_view(&self) -> FrameView {
        self.frame_view_at(clock())
    }

    /// [`Session::frame_view`] at this game's `local` milliseconds.
    fn frame_view_at(&self, local: f64) -> FrameView {
        match self.lock() {
            Ok(mut state) => {
                let status = state.status.clone().unwrap_or(Status::Connecting);
                let me = online(&status);
                FrameView {
                    me,
                    status,
                    in_world: state.in_world,
                    entities: state.remotes.entities(local, me),
                    others: state.remotes.poses(local),
                    server_clock: state.remotes.server_now(local),
                    shared_clock: state.shared_clock_at(local),
                }
            }
            Err(_) => FrameView {
                status: Status::Connecting,
                me: None,
                in_world: false,
                entities: Vec::new(),
                others: Vec::new(),
                server_clock: None,
                shared_clock: None,
            },
        }
    }

    /// The other players near this one, where they are shown now (interpolated).
    pub fn others(&self) -> Vec<(PlayerId, Transform)> {
        self.others_at(clock())
    }

    /// [`Session::others`] at this game's `local` milliseconds.
    fn others_at(&self, local: f64) -> Vec<(PlayerId, Transform)> {
        self.lock()
            .map(|state| state.remotes.poses(local))
            .unwrap_or_default()
    }

    /// The shared vehicles near this player, where they are shown at this game's `local`
    /// milliseconds (interpolated), with the server's decisions as its newest view has them.
    /// The frame reads them through [`Session::frame_view`]; this getter is the reference it is
    /// tested against.
    #[cfg(test)]
    fn entities_at(&self, local: f64) -> Vec<Shared> {
        self.lock()
            .map(|state| {
                let me = state.status.as_ref().and_then(online);
                state.remotes.entities(local, me)
            })
            .unwrap_or_default()
    }

    /// The server's clock at this game's `local` milliseconds. The frame reads it through
    /// [`Session::frame_view`]; this getter is the reference it is tested against.
    #[cfg(test)]
    fn server_clock_at(&self, local: f64) -> Option<u32> {
        self.lock().ok()?.remotes.server_now(local)
    }

    /// How old the newest sample of `player` is, in milliseconds (the stand-ins' check line).
    pub(crate) fn sample_age(&self, player: PlayerId) -> Option<f64> {
        self.lock().ok()?.remotes.age(player, clock())
    }

    /// The server's time of the state `player` is shown in now, in its milliseconds.
    pub(crate) fn sampled_at(&self, player: PlayerId) -> Option<u32> {
        self.lock().ok()?.remotes.sampled_at_of(player, clock())
    }

    /// The server's times of what is shown now: of shared entities, and of each player in
    /// range at their own delay. What the reports of shots and blasts name.
    pub fn shown(&self) -> Shown {
        let local = clock();
        let Ok(state) = self.lock() else {
            return Shown::default();
        };
        let remotes = &state.remotes;
        Shown {
            around: remotes.shown_at(local),
            entities: remotes.entities_shown_at(local).collect(),
            players: remotes
                .players()
                .filter_map(|id| Some((id, remotes.shown_at_of(id, local)?)))
                .collect(),
        }
    }

    /// How far behind the newest state each player in range is drawn now, in milliseconds.
    pub fn delays(&self) -> Vec<(PlayerId, f64)> {
        let local = clock();
        let Ok(state) = self.lock() else {
            return Vec::new();
        };
        let remotes = &state.remotes;
        remotes
            .players()
            .filter_map(|id| Some((id, remotes.delay_of(id, local)?)))
            .collect()
    }

    /// Each player in range as they are drawn now: how far behind the newest state, and how their
    /// samples have been arriving.
    pub(crate) fn drawn(&self) -> Vec<(PlayerId, f64, Option<romevi_session::remote::Arrivals>)> {
        let local = clock();
        let Ok(state) = self.lock() else {
            return Vec::new();
        };
        let remotes = &state.remotes;
        remotes
            .players()
            .filter_map(|id| Some((id, remotes.delay_of(id, local)?, remotes.arrivals_of(id))))
            .collect()
    }

    /// Whether this game is in the server's world: others are shown only then.
    pub fn in_world(&self) -> bool {
        self.lock().is_ok_and(|state| state.in_world)
    }

    /// Who is on the server, as last read.
    pub fn roster(&self) -> Option<Snapshot> {
        self.lock().ok()?.roster.clone()
    }

    pub fn status(&self) -> Status {
        self.lock()
            .ok()
            .and_then(|s| s.status.clone())
            .unwrap_or(Status::Connecting)
    }

    /// Leave the server and give the lease back.
    pub fn leave(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// [`Session::leave`], on the way to another server, which the one left hears.
    pub(crate) fn leave_for_another(&self) {
        if let Ok(mut state) = self.lock() {
            state.goes_on = true;
        }
        self.leave();
    }

    /// Whether the player goes on to another server.
    pub(crate) fn goes_on(&self) -> bool {
        self.lock().is_ok_and(|state| state.goes_on)
    }

    /// Whether the session's thread has ended (it left, or never got on).
    pub(crate) fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    /// Whether the player was on the server at all: a session that never was left nothing of it in the
    /// game, so another can take its place.
    pub(crate) fn has_entered(&self) -> bool {
        self.entered.load(Ordering::Acquire)
    }

    /// The session's thread ends now: its last step.
    pub(crate) fn set_ended(&self) {
        self.ended.store(true, Ordering::Release);
    }

    /// The game is ending itself: send the server `notice` (once, if the connection allows),
    /// then leave as [`Session::leave`] does. The session goes offline with the notice's
    /// reason.
    pub fn end(&self, notice: ToServer) {
        if let Ok(mut state) = self.lock() {
            state.ending = Some(notice);
        }
        self.stop.store(true, Ordering::Relaxed);
    }

    pub(crate) fn take_ending(&self) -> Option<ToServer> {
        self.lock().ok()?.ending.take()
    }

    pub(crate) fn set_status(&self, status: Status) {
        if let Ok(mut state) = self.lock() {
            state.status = Some(status);
        }
    }

    pub(crate) fn pose(&self) -> Option<Transform> {
        self.lock().ok().and_then(|s| s.pose)
    }

    pub(crate) fn set_in_world(&self, in_world: bool) {
        if let Ok(mut state) = self.lock() {
            state.in_world = in_world;
            if !in_world {
                state.remotes.clear();
                state.shared_clock.clear();
            }
        }
    }

    /// Whether the story is ended, or why it never will be.
    pub(crate) fn story(&self) -> Result<bool, String> {
        let state = self
            .lock()
            .map_err(|_| "The session stopped.".to_string())?;
        match &state.free_roam_failed {
            Some(reason) => Err(reason.clone()),
            None => Ok(state.free_roam),
        }
    }
}

/// The player's server id in `status`, when it is online.
fn online(status: &Status) -> Option<PlayerId> {
    match status {
        Status::Online { player } => Some(PlayerId::new(*player)),
        _ => None,
    }
}

/// The session and its number in this game run. The first starts with the first tick (the
/// player is in the world by then); a switch to another server puts a new one in its place.
struct Held {
    generation: u64,
    session: Session,
}

/// The session now, none before the first tick and while a switch is between two.
static SESSION: Mutex<Option<Held>> = Mutex::new(None);

fn held() -> MutexGuard<'static, Option<Held>> {
    SESSION.lock().unwrap_or_else(|e| e.into_inner())
}

/// The running session, if the game got far enough to start one.
pub fn current() -> Option<Session> {
    held().as_ref().map(|held| held.session.clone())
}

/// The running session, or one started with `start` when there is none and none was ever
/// started (the first tick). After a switch took the old one away, none starts here: the
/// switch starts the next ([`replace`]).
pub(crate) fn current_or_start(start: impl FnOnce() -> Session) -> Option<Session> {
    let mut held = held();
    if held.is_none() && GENERATION.load(Ordering::Acquire) == 0 {
        GENERATION.store(1, Ordering::Release);
        *held = Some(Held {
            generation: 1,
            session: start(),
        });
    }
    held.as_ref().map(|held| held.session.clone())
}

/// The number of the session now: 1 for the first, one more for each switch.
pub(crate) fn generation() -> u64 {
    held().as_ref().map_or(0, |held| held.generation)
}

/// The last generation given, so a session between two keeps counting.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Take the session away (a switch leaves its server): from now on no reader sees it. The
/// caller stops it.
pub(crate) fn take() -> Option<Session> {
    held().take().map(|held| held.session)
}

/// Put `session` in place as the next generation (a switch joins the next server); its number.
pub(crate) fn replace(session: Session) -> u64 {
    let mut held = held();
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    *held = Some(Held {
        generation,
        session,
    });
    generation
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;

    use romevi_session::entity::{Body, Detail, ENTITY_BASE, EntityId, Kind};

    use super::*;

    thread_local! {
        /// The locks the session's methods took on this thread.
        pub(crate) static LOCKS: Cell<usize> = const { Cell::new(0) };
    }

    /// The locks `read` takes of the session's state.
    fn locks_of(read: impl FnOnce()) -> usize {
        let before = LOCKS.with(Cell::get);
        read();
        LOCKS.with(Cell::get) - before
    }

    #[test]
    fn a_switch_swaps_the_session_and_readers_see_only_the_new_one() {
        // The holder is the game run's: this test alone fills it.
        let first = Session::default();
        let started = current_or_start(|| first.clone()).expect("the first starts");
        assert!(Arc::ptr_eq(&started.state, &first.state));
        let before = generation();
        // The switch takes the old one away: no reader sees it from then on, and none starts.
        let old = take().expect("the old one");
        assert!(Arc::ptr_eq(&old.state, &first.state));
        assert!(current().is_none());
        assert!(current_or_start(Session::default).is_none());
        // The old thread ends before the new session is put in place.
        old.leave();
        old.set_ended();
        assert!(old.has_ended());
        let next = Session::default();
        let swapped = replace(next.clone());
        assert_eq!(swapped, before + 1);
        assert_eq!(generation(), swapped);
        let now = current().expect("the new one");
        assert!(Arc::ptr_eq(&now.state, &next.state));
        assert!(!now.has_ended());
    }

    /// This game's milliseconds the views arrive at, and the time the frames read them at.
    const ARRIVED: f64 = 1_000.0;
    const READ_AT: f64 = 1_180.0;
    /// The server's milliseconds of the two views, and the time between them.
    const SERVER_TIME: u32 = 50_000;
    const VIEW_EVERY: u32 = 50;

    fn shared(n: u32, kind: Kind, x: f32) -> Shared {
        Shared {
            id: EntityId::new(u64::from(ENTITY_BASE + n)).unwrap(),
            kind,
            model: u64::from(n),
            body: Body::at([x, 0.0, 0.0], 0.0),
            simulator: None,
            generation: 1,
            take: romevi_session::entity::Take::ALL,
            seats: Vec::new(),
            street: false,
            event: false,
            detail: Detail::None,
        }
    }

    /// A session online and in the world, with two views of two players and three entities.
    fn playing() -> Session {
        let session = Session::default();
        session.set_status(Status::Online { player: 7 });
        session.set_in_world(true);
        for (view, x) in [(0, 0.0_f32), (1, 4.0)] {
            let players = [
                (PlayerId::new(2), Transform::new([x, 1.0, 0.0], 0.0).ok()),
                (PlayerId::new(3), Transform::new([0.0, x, 0.0], 0.0).ok()),
            ];
            let entities = [
                shared(1, Kind::Vehicle, x),
                shared(2, Kind::Ped, x + 1.0),
                shared(3, Kind::Object, x + 2.0),
            ];
            session.state.lock().unwrap().remotes.receive(
                SERVER_TIME + view * VIEW_EVERY,
                ARRIVED + f64::from(view * VIEW_EVERY),
                &players,
                &entities,
            );
        }
        session
    }

    /// The view as the getters give it, one lock each.
    fn from_getters(session: &Session, local: f64) -> FrameView {
        let status = session.status();
        FrameView {
            // As the frame read it from the status.
            me: match status {
                Status::Online { player } => Some(PlayerId::new(player)),
                _ => None,
            },
            status,
            in_world: session.in_world(),
            entities: session.entities_at(local),
            others: session.others_at(local),
            server_clock: session.server_clock_at(local),
            shared_clock: session.shared_clock_of(local),
        }
    }

    #[test]
    fn a_frame_s_view_is_what_the_getters_give() {
        let session = playing();
        let view = session.frame_view_at(READ_AT);
        assert_eq!(view, from_getters(&session, READ_AT));
        assert_eq!(view.status, Status::Online { player: 7 });
        assert_eq!(view.me, Some(PlayerId::new(7)));
        assert!(view.in_world);
        assert_eq!(view.entities.len(), 3);
        assert_eq!(view.others.len(), 2);
        assert!(view.server_clock.is_some());
    }

    #[test]
    fn a_session_offline_and_out_of_the_world_gives_the_same_view_as_its_getters() {
        let session = playing();
        session.set_in_world(false);
        session.set_status(Status::Offline("The server closed.".into()));
        let view = session.frame_view_at(READ_AT);
        assert_eq!(view, from_getters(&session, READ_AT));
        assert!(view.entities.is_empty() && view.others.is_empty());
        let fresh = Session::default();
        assert_eq!(fresh.frame_view_at(READ_AT), from_getters(&fresh, READ_AT));
        assert_eq!(fresh.frame_view_at(READ_AT).status, Status::Connecting);
    }

    #[test]
    fn a_poisoned_session_gives_the_same_view_as_its_getters() {
        let session = playing();
        let holder = session.clone();
        let _ = std::thread::spawn(move || {
            let _held = holder.state.lock();
            panic!("poison the session's lock");
        })
        .join();
        assert!(session.state.is_poisoned());
        let view = session.frame_view_at(READ_AT);
        assert_eq!(view, from_getters(&session, READ_AT));
        assert_eq!(view.status, Status::Connecting);
        assert!(!view.in_world && view.entities.is_empty() && view.others.is_empty());
    }

    /// The frame used to read the session through its getters: the status twice, whether the game
    /// is in the world at each of ten steps, the entities and the players. Its view is one lock.
    #[test]
    fn a_frame_reads_the_session_under_one_lock() {
        /// The steps that asked whether the game is in the server's world.
        const IN_WORLD_READS: usize = 10;
        let session = playing();
        let getters = locks_of(|| {
            let _ = session.status();
            for _ in 0..IN_WORLD_READS {
                let _ = session.in_world();
            }
            let _ = session.status();
            let _ = session.entities_at(READ_AT);
            let _ = session.others_at(READ_AT);
        });
        assert_eq!(getters, IN_WORLD_READS + 4);
        assert_eq!(locks_of(|| drop(session.frame_view_at(READ_AT))), 1);
        assert_eq!(locks_of(|| drop(session.frame_view())), 1);
    }
}

/// The server's times (its milliseconds) of what a game shows at one moment: shared entities
/// (and anything not a player) at one, each player in range at their own delay.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    /// Of what is around this player as a whole.
    pub around: Option<u32>,
    pub entities: std::collections::BTreeMap<EntityId, u32>,
    pub players: std::collections::BTreeMap<PlayerId, u32>,
}

impl Shown {
    /// The moment a report about `target` (a player's id, an entity's, or none) names; 0 before
    /// anything was shown.
    pub fn of(&self, target: Option<u64>) -> u32 {
        target
            .and_then(|id| match EntityId::new(id) {
                Some(entity) => self.entities.get(&entity).copied(),
                None => self.players.get(&PlayerId::new(id)).copied(),
            })
            .or(self.around)
            .unwrap_or(0)
    }
}
