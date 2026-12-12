//! Free roam: the game's own story never runs while the player is online.
//!
//! A fresh online save starts the game's story (its prologue). Once the player is in control in
//! the world, the framework ends every game script thread but its own, every frame, so missions,
//! cutscenes and their scripts stop and stay stopped. This is what the previous framework's
//! `story_isolation` did (recovered from the protocol 10 client, see `docs/framework/GAME.md`):
//!
//! 1. **Ready:** the player is really in control: the game's own position for the player (native
//!    91) is within [`READY_DISTANCE`] of the pose in memory, natives 78 and 80 (for the player
//!    index native 39 gives) say yes, natives 79 and 90 say no.
//! 2. **Settled:** ready for [`SETTLE`] without a break. From then on it stays settled.
//! 3. **Sweep**, every frame once settled: end each other thread that is running or waiting
//!    (state 1 or 2), and check the framework's thread survived each one.
//! 4. **Isolated:** [`CLEAN_PASSES`] sweeps in a row found nothing left to end. Any thread that
//!    starts later is ended by the next sweep and the story is not isolated until it is clean again.

use std::time::{Duration, Instant};

use crate::image::Image;
use crate::natives::{self, Verified};
use crate::player::Pose;
use crate::script::{self, OWNED_PRIORITY};

/// How long the player must have been in control before the story is ended.
pub const SETTLE: Duration = Duration::from_secs(2);
/// How far the game's idea of the player's position may be from the pose in memory.
pub const READY_DISTANCE: f32 = 50.0;
/// Sweeps in a row that end nothing before the story counts as isolated.
pub const CLEAN_PASSES: u8 = 2;

/// The local player's index (fits a byte).
pub const PLAYER_INDEX: usize = 39;
/// Nonzero while the local player is playing; takes the player index.
pub const PLAYER_PLAYING: usize = 80;
/// Nonzero when the player can act.
pub const PLAYER_ACTIVE: usize = 78;
/// Nonzero while the game holds the player back (zero when in control).
pub const PLAYER_HELD: usize = 79;
/// Nonzero while something else is in charge of the screen (zero when playing).
pub const SCREEN_TAKEN: usize = 90;
/// The local player's position, as three f32 packed into the first result slots.
pub const PLAYER_POSITION: usize = 91;

/// Every native free roam needs: readiness and ending threads.
pub const REQUIRED: [usize; 7] = [
    PLAYER_INDEX,
    PLAYER_PLAYING,
    PLAYER_ACTIVE,
    PLAYER_HELD,
    SCREEN_TAKEN,
    PLAYER_POSITION,
    natives::TERMINATE_THREAD,
];

/// Thread states that are alive: running and waiting.
const ALIVE: [u32; 2] = [1, 2];

/// What the readiness natives answered, in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Readiness {
    pub pose: Option<Pose>,
    pub position: Option<[f32; 3]>,
    pub active: bool,
    pub playing: bool,
    pub held: bool,
    pub screen_taken: bool,
}

impl Readiness {
    /// Whether the player is in control in the world.
    pub fn ready(&self) -> bool {
        let close = match (self.pose, self.position) {
            (Some(pose), Some(position)) => {
                let [x, y, z] = position;
                let [px, py, pz] = pose.position;
                let distance = (x - px).hypot(y - py).hypot(z - pz);
                distance.is_finite() && distance <= READY_DISTANCE
            }
            _ => false,
        };
        close && self.active && self.playing && !self.held && !self.screen_taken
    }
}

/// Where free roam is: waiting for the player, settling, or sweeping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Isolation {
    ready_since: Option<Instant>,
    settled: bool,
    clean: u8,
}

/// What one frame did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    /// Threads ended this frame.
    pub ended: u32,
    /// Whether the story is isolated after this frame.
    pub isolated: bool,
}

impl Isolation {
    pub const fn new() -> Self {
        Self {
            ready_since: None,
            settled: false,
            clean: 0,
        }
    }

    /// Whether sweeping has begun: the player was ready for [`SETTLE`].
    pub fn settled(&self) -> bool {
        self.settled
    }

    /// Whether the last [`CLEAN_PASSES`] sweeps ended nothing.
    pub fn isolated(&self) -> bool {
        self.clean >= CLEAN_PASSES
    }

    /// Note this frame's readiness; true when the sweep should run.
    pub fn settle(&mut self, ready: bool, now: Instant) -> bool {
        if self.settled {
            return true;
        }
        match (ready, self.ready_since) {
            (false, _) => self.ready_since = None,
            (true, None) => self.ready_since = Some(now),
            (true, Some(since)) if now.saturating_duration_since(since) >= SETTLE => {
                self.settled = true;
            }
            (true, Some(_)) => {}
        }
        self.settled
    }

    /// Count a sweep that ended `ended` threads.
    pub fn swept(&mut self, ended: u32) -> Pass {
        self.clean = if ended == 0 {
            self.clean.saturating_add(1).min(CLEAN_PASSES)
        } else {
            0
        };
        Pass {
            ended,
            isolated: self.isolated(),
        }
    }
}

/// Which threads to end: every live one but the framework's.
pub fn doomed(threads: &[script::Thread], owner: u32) -> Vec<u32> {
    threads
        .iter()
        .filter(|t| t.id != 0 && t.id != owner && ALIVE.contains(&t.state))
        .map(|t| t.id)
        .collect()
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("the natives free roam needs are missing: {0:?}")]
    Natives(Vec<usize>),
    #[error("the framework's script thread did not survive ending the story")]
    Lost,
}

/// Ask the game whether the player is in control.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), with [`REQUIRED`] verified.
pub unsafe fn readiness(image: &Image) -> Readiness {
    // SAFETY (all calls): the caller's promise; each native gets the arguments it takes.
    let index = unsafe { natives::call(image, PLAYER_INDEX, &[]) }[0];
    if index > 0xFF {
        return Readiness::default();
    }
    let packed = unsafe { natives::call(image, PLAYER_POSITION, &[]) };
    let position = [
        natives::as_float(packed[0]),
        natives::as_float(packed[0] >> 32),
        natives::as_float(packed[1]),
    ];
    Readiness {
        pose: crate::player::local(image),
        position: position.iter().all(|v| v.is_finite()).then_some(position),
        held: unsafe { natives::call(image, PLAYER_HELD, &[]) }[0] != 0,
        active: unsafe { natives::call(image, PLAYER_ACTIVE, &[]) }[0] != 0,
        playing: unsafe { natives::call(image, PLAYER_PLAYING, &[index]) }[0] != 0,
        screen_taken: unsafe { natives::call(image, SCREEN_TAKEN, &[]) }[0] != 0,
    }
}

/// One frame of free roam: wait for the player, then end every other script thread.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick` of thread `owner`), on the game's main
/// thread.
pub unsafe fn tick(
    image: &Image,
    verified: Verified,
    owner: u32,
    isolation: &mut Isolation,
    now: Instant,
) -> Result<Pass, Error> {
    if !verified.all(&REQUIRED) {
        return Err(Error::Natives(
            REQUIRED
                .iter()
                .copied()
                .filter(|&i| !verified.has(i))
                .collect(),
        ));
    }
    let ready = isolation.settled() || unsafe { readiness(image) }.ready();
    if !isolation.settle(ready, now) {
        return Ok(Pass::default());
    }
    let mut ended = 0;
    for id in doomed(&script::threads(image), owner) {
        // SAFETY: the caller's promise; TERMINATE_THREAD takes a thread id.
        unsafe { natives::call(image, natives::TERMINATE_THREAD, &[u64::from(id)]) };
        ended += 1;
        let ours = unsafe { script::lookup(image, owner) }.is_some_and(|t| {
            t.hash == script::HOST_SCRIPT_HASH
                && t.state == script::OWNED_STATE
                && t.priority == OWNED_PRIORITY
                && t.context != 0
        });
        if !ours {
            return Err(Error::Lost);
        }
    }
    Ok(isolation.swept(ended))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: u32, state: u32) -> script::Thread {
        script::Thread {
            address: 0x1000 + u64::from(id),
            id,
            hash: 7,
            state,
            priority: 0,
            stack: 0,
            context: 1,
        }
    }

    fn ready() -> Readiness {
        Readiness {
            pose: Some(Pose {
                position: [10.0, 20.0, 5.0],
                heading: 0.0,
            }),
            position: Some([12.0, 21.0, 5.5]),
            active: true,
            playing: true,
            held: false,
            screen_taken: false,
        }
    }

    #[test]
    fn ready_only_in_control_and_where_memory_says() {
        assert!(ready().ready());
        for not in [
            Readiness {
                position: Some([200.0, 21.0, 5.0]),
                ..ready()
            },
            Readiness {
                pose: None,
                ..ready()
            },
            Readiness {
                position: None,
                ..ready()
            },
            Readiness {
                active: false,
                ..ready()
            },
            Readiness {
                playing: false,
                ..ready()
            },
            Readiness {
                held: true,
                ..ready()
            },
            Readiness {
                screen_taken: true,
                ..ready()
            },
        ] {
            assert!(!not.ready(), "{not:?}");
        }
    }

    #[test]
    fn sweeps_only_after_settling_and_then_for_good() {
        let start = Instant::now();
        let mut isolation = Isolation::default();
        assert!(!isolation.settle(true, start));
        assert!(!isolation.settle(true, start + Duration::from_secs(1)));
        // A break starts the wait again.
        assert!(!isolation.settle(false, start + Duration::from_millis(1500)));
        assert!(!isolation.settle(true, start + Duration::from_secs(2)));
        assert!(!isolation.settle(true, start + Duration::from_millis(3900)));
        assert!(isolation.settle(true, start + Duration::from_secs(4)));
        // Settled stays settled, even when the checks would say otherwise.
        assert!(isolation.settle(false, start + Duration::from_secs(5)));
    }

    #[test]
    fn isolated_after_two_clean_sweeps_and_not_after_a_story_thread_returns() {
        let mut isolation = Isolation::default();
        assert_eq!(
            isolation.swept(14),
            Pass {
                ended: 14,
                isolated: false
            }
        );
        assert!(!isolation.swept(0).isolated);
        assert!(isolation.swept(0).isolated);
        assert!(isolation.swept(0).isolated);
        assert!(!isolation.swept(1).isolated, "a mission script came back");
        assert!(!isolation.swept(0).isolated);
        assert!(isolation.swept(0).isolated);
    }

    #[test]
    fn ends_every_live_thread_but_the_framework() {
        let threads = [
            thread(1, 2),
            thread(5, 1),
            thread(9, 2),
            thread(11, 0), // not running
            thread(12, 3), // killed already
            thread(0, 2),  // no id
        ];
        assert_eq!(doomed(&threads, 9), vec![1, 5]);
    }
}
