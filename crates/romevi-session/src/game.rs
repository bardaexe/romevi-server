//! Exchanges world state between the title thread and the private session worker.
//!
//! The title puts its observations here (its avatar's motion, the Story
//! host's protagonist and checkpoint) and reads back the lobby the server
//! decided. The worker sends each observation when it changes and applies
//! nothing itself.

use std::{
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use crate::{Connection, Error, Hostile, Motion, Snapshot, Transform};
pub use crate::{Control, PlayerId, Role, StoryCast, StoryCharacter, StoryCheckpoint, StoryState};

mod actors;
pub use actors::{Actors, Apply, GuestSpawn, World};
mod extras;
pub use extras::{Crowd, Extras};

const LOBBY_INTERVAL: Duration = Duration::from_secs(1);
const MOTION_INTERVAL: Duration = Duration::from_millis(50);

/// Local avatar transform observed in this title process.
pub use crate::Transform as AvatarTransform;
pub use crate::{
    action, Action, Combat, Gait, Hit, Hostile as HostileReport, Ride, Seen, Wound, DRIVER, MAX_HIT,
    MAX_HOSTILES, MAX_SEAT, MAX_WANTED,
};

/// The most hits that wait for the next exchange.
const MAX_PENDING_HITS: usize = 4 * crate::MAX_HITS;

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
static ACTIVE: Mutex<Weak<GameLink>> = Mutex::new(Weak::new());
static AVATAR_SAMPLER: OnceLock<fn() -> Option<AvatarTransform>> = OnceLock::new();

pub fn register_avatar_sampler(sample: fn() -> Option<AvatarTransform>) -> bool {
    AVATAR_SAMPLER.set(sample).is_ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SessionId(u64);

#[derive(Clone)]
pub struct Frame {
    pub session: SessionId,
    pub local_player: PlayerId,
    pub role: Role,
    pub snapshot: Arc<Snapshot>,
}

pub struct GameLink {
    session: SessionId,
    role: Role,
    exchange: Mutex<Exchange>,
}

#[derive(Default)]
struct Exchange {
    frame: Option<Frame>,
    motion: Option<(u64, Motion)>,
    control: Option<Control>,
    /// The last report the server acknowledged, so an unchanged one is not
    /// sent again every 50 ms.
    control_sent: Option<Control>,
    /// The checkpoint the host's title reports, and the last one the server
    /// answered, accepted or not.
    progress: Option<StoryCheckpoint>,
    progress_sent: Option<StoryCheckpoint>,
    /// The world epoch last reported as loaded.
    loaded_sent: Option<u64>,
    /// The hostiles near the player its title last found, for that world
    /// epoch; sent once each time the title looks again.
    nearby: Option<(u64, Vec<Hostile>)>,
    /// Hits the title saw since the last exchange, for that world epoch.
    hits: Vec<(u64, crate::Hit)>,
    sequence: u32,
    title_attached: bool,
}

impl GameLink {
    /// Used from the title tick. A busy session worker does not stall the game.
    pub fn frame(&self) -> Option<Frame> {
        self.exchange.try_lock().ok()?.frame.clone()
    }

    /// The caller samples its avatar after loading the indicated world.
    pub fn update_avatar(&self, world_epoch: u64, avatar: Option<Transform>) -> bool {
        let Ok(mut exchange) = self.exchange.try_lock() else {
            return false;
        };
        if !exchange
            .frame
            .as_ref()
            .is_some_and(|frame| frame.snapshot.world_epoch == world_epoch)
        {
            return false;
        }
        exchange.title_attached = true;
        exchange.sequence = exchange.sequence.wrapping_add(1);
        exchange.motion = Some((
            world_epoch,
            Motion {
                sequence: exchange.sequence,
                transform: avatar,
            },
        ));
        true
    }

    /// The people who fight this player near it, as its title found them
    /// (`ROMEVI_COOP_HOSTILES`). Sent after the next motion; the server
    /// decides who else sees them.
    pub fn update_nearby(&self, world_epoch: u64, hostiles: Vec<Hostile>) -> bool {
        let Ok(mut exchange) = self.exchange.try_lock() else {
            return false;
        };
        if !exchange
            .frame
            .as_ref()
            .is_some_and(|frame| frame.snapshot.world_epoch == world_epoch)
        {
            return false;
        }
        exchange.nearby = Some((world_epoch, hostiles));
        true
    }

    /// Hits the title saw (`ROMEVI_COOP_COMBAT`), sent with the next
    /// exchange; the server decides what each one does. At most
    /// `MAX_PENDING_HITS` wait, the oldest are dropped.
    pub fn report_hits(&self, world_epoch: u64, hits: &[crate::Hit]) {
        if hits.is_empty() {
            return;
        }
        let mut exchange = self.exchange.lock().unwrap_or_else(|e| e.into_inner());
        exchange.hits.extend(hits.iter().map(|hit| (world_epoch, *hit)));
        let extra = exchange.hits.len().saturating_sub(MAX_PENDING_HITS);
        exchange.hits.drain(..extra);
    }

    /// The Story host's observation of the protagonist it controls. The
    /// worker sends it only when it differs from the last one acknowledged.
    pub fn update_control(&self, control: Control) -> bool {
        if self.role != Role::Host {
            return false;
        }
        let Ok(mut exchange) = self.exchange.try_lock() else {
            return false;
        };
        if !exchange
            .frame
            .as_ref()
            .is_some_and(|frame| frame.snapshot.mode == crate::Mode::Story)
        {
            return false;
        }
        exchange.control = Some(control);
        true
    }

    /// The Story host's report of the checkpoint its title is at. The
    /// worker sends it only when it changed; the server decides.
    ///
    /// shortcut: nothing calls this yet. Reading the checkpoint id from the
    /// title is the missing title integration (docs/coop-server-authority.md,
    /// 2.2 C); the server side and the protocol are ready for it.
    pub fn update_progress(&self, checkpoint: StoryCheckpoint) -> bool {
        if self.role != Role::Host {
            return false;
        }
        let Ok(mut exchange) = self.exchange.try_lock() else {
            return false;
        };
        if !exchange.frame.as_ref().is_some_and(|frame|frame.snapshot.mode==crate::Mode::Story){return false;}
        exchange.progress = Some(checkpoint);
        true
    }
}

/// The title may hold the returned link across ticks. After leaving, it yields no frame.
pub fn current() -> Option<Arc<GameLink>> {
    ACTIVE.try_lock().ok()?.upgrade()
}

/// Owned by the networking worker, with no socket calls made by the title.
pub struct Worker(Arc<GameLink>);

impl Worker {
    pub fn attach(role: Role) -> Self {
        let link = Arc::new(GameLink {
            session: SessionId(NEXT_SESSION.fetch_add(1, Ordering::Relaxed)),
            role,
            exchange: Mutex::new(Exchange::default()),
        });
        *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(&link);
        Self(link)
    }

    pub fn exchange(
        &self,
        connection: &mut Connection,
    ) -> Result<(Arc<Snapshot>, Duration), Error> {
        if let Some(sample) = AVATAR_SAMPLER.get()
            && let Some(frame) = self.0.frame()
        {
            self.0.update_avatar(frame.snapshot.world_epoch, sample());
        }
        let (motion, control, progress, loaded, title_attached, nearby, hits) = {
            let mut slot = self.0.exchange.lock().unwrap_or_else(|e| e.into_inner());
            let sent = slot.control_sent;
            let control = slot.control.take().filter(|control| sent != Some(*control));
            let sent = slot.progress_sent;
            let progress = slot.progress.take().filter(|mark| sent != Some(*mark));
            let sent = slot.loaded_sent;
            let loaded = slot
                .motion
                .map(|(epoch, _)| epoch)
                .filter(|epoch| sent != Some(*epoch));
            let hits = std::mem::take(&mut slot.hits);
            (slot.motion.take(), control, progress, loaded, slot.title_attached, slot.nearby.take(), hits)
        };
        // First, so that the motion below is not ignored as from a world
        // this client has not loaded.
        if let Some(epoch) = loaded {
            connection.report_loaded(epoch)?;
            self.0
                .exchange
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .loaded_sent = Some(epoch);
        }
        if let Some(mark) = progress {
            // A refused report is the server's decision, not a lost
            // connection; it is not sent again until the title moves on.
            match connection.report_progress(mark) {
                Ok(()) | Err(Error::Progress) => {}
                Err(error) => return Err(error),
            }
            self.0
                .exchange
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .progress_sent = Some(mark);
        }
        // Before the motion, so the server measures that motion against the
        // avatar it belongs to.
        if let Some(control) = control {
            connection.observe_control(control)?;
            self.0
                .exchange
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .control_sent = Some(control);
        }
        let snapshot = Arc::new(match motion {
            Some((epoch, motion)) => connection.synchronize(epoch, motion)?,
            None => connection.snapshot()?,
        });
        // After the motion, which the server measures the report against.
        if let Some((epoch, hostiles)) = nearby.filter(|(epoch, _)| *epoch == snapshot.world_epoch) {
            connection.report_nearby(epoch, &hostiles)?;
        }
        let hits: Vec<crate::Hit> =
            hits.into_iter().filter(|(epoch, _)| *epoch == snapshot.world_epoch).map(|(_, hit)| hit).collect();
        for batch in hits.chunks(crate::MAX_HITS) {
            connection.report_hits(snapshot.world_epoch, batch)?;
        }
        self.0
            .exchange
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .frame = Some(Frame {
            session: self.0.session,
            local_player: connection.player_id,
            role: self.0.role,
            snapshot: Arc::clone(&snapshot),
        });
        let interval = if title_attached {
            MOTION_INTERVAL
        } else {
            LOBBY_INTERVAL
        };
        Ok((snapshot, interval))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if active.ptr_eq(&Arc::downgrade(&self.0)) {
            *active = Weak::new();
        }
        *self.0.exchange.lock().unwrap_or_else(|e| e.into_inner()) = Exchange::default();
    }
}
