// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Free roam: the game's own story never runs while the player is online.
//!
//! A fresh online save starts the game's story (its prologue). Once the player is in control in
//! the world, the framework asks every mission and other story script to leave, the way the
//! game's own script launcher does, and ends the ones that do not. It keeps the story's own
//! script, `story000` ([`STORY_HASH`]): that script runs the pause menu and the map, which do not
//! open without it. It also keeps the pause menu's Photo Mode ([`PHOTO_MODE_HASH`]), no mission.
//! From then on the game may start no other script by name ([`start_allowed`], used by
//! `hooks::starts`).
//!
//! 1. **Ready:** the player is really in control: the game's own position for the player (native
//!    91) is within [`READY_DISTANCE`] of the pose in memory, natives 78 and 80 (for the player
//!    index native 39 gives) say yes, natives 79 and 90 say no.
//! 2. **Settled:** [`AFTER_LOADING`] after the game asked to take its loading screen down (the
//!    framework holds the screen and notes the ask), or else ready for [`SETTLE`] without a break.
//!    From then on it stays settled, and [`begun`] is true. The first way ends the opening mission
//!    as its cutscene has only just begun, under the held loading screen; the second is the
//!    fallback when the screen could not be held or the ask never came.
//! 3. **Plan**, every frame once settled, over the threads that are alive (state 1 or 2):
//!    - **keep** `story000`, Photo Mode, the framework's own thread and every animation script
//!      thread (the other kind, [`script::Kind::Animation`]); they are never touched;
//!    - **ask** each other script thread to exit (`_REQUEST_THREAD_EXIT`), once per thread;
//!    - **end** (`TERMINATE_THREAD`) a thread still alive [`GRACE`] after it was asked, and check
//!      the framework's thread survived it.
//! 4. **Isolated:** [`CLEAN_PASSES`] plans in a row found no script thread alive but `story000`
//!    and the framework's. A script that starts later anyway is asked to leave in turn, and the
//!    story is not isolated until it is gone.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::image::Image;
use crate::natives::{self, Verified};
use crate::player::Pose;
use crate::script::{self, Kind, OWNED_PRIORITY};

/// How long the player must have been in control before the story is ended.
pub const SETTLE: Duration = Duration::from_secs(2);
/// How long after the game asked to take its loading screen down the story is ended. The opening
/// mission has set the world up when it asks; its cutscene has only just begun. Asked to leave
/// before it asks, the mission leaves the loading screen up and the world never comes up.
pub const AFTER_LOADING: Duration = Duration::from_millis(500);
/// How far the game's idea of the player's position may be from the pose in memory.
pub const READY_DISTANCE: f32 = 50.0;
/// Plans in a row that find no script to ask or end before the story counts as isolated.
pub const CLEAN_PASSES: u8 = 2;
/// How long a script asked to exit has to leave before it is ended.
pub const GRACE: Duration = Duration::from_secs(10);
/// The highest index a player can have; more is no player.
const MAX_PLAYER_INDEX: u64 = 0xFF;
/// The game's story script, `story000`. It runs the pause menu and the map (it alone imports
/// their script library), so it is never asked to exit or ended. The framework's own thread is a
/// copy of it.
pub const STORY_HASH: u32 = script::HOST_SCRIPT_HASH;
/// The pause menu's Photo Mode, the script `photomode` (the game's name hash of it). The menu
/// starts it when the player picks Photo Mode; refused, the button does nothing. It is no
/// mission, so free roam lets it start and keeps it.
pub const PHOTO_MODE_HASH: u32 = 0xE1B6_886F;

/// Whether free roam keeps the script `hash` as one of the game's own tools (the story's
/// script, Photo Mode), the street event this game hosts ([`super::events::keeps`]) or one the
/// development probe names ([`crate::probe::allows`]).
fn kept(hash: u32) -> bool {
    tool(hash) || crate::probe::allows(hash) || super::events::keeps(hash)
}

/// Whether the script `hash` is one of the game's own tools free roam always keeps.
fn tool(hash: u32) -> bool {
    hash == STORY_HASH || hash == PHOTO_MODE_HASH
}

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

/// Set once free roam has begun asking the story to leave; from then on only [`STORY_HASH`] may
/// start ([`start_allowed`]). Never cleared: the game's story does not come back in a session.
static BEGUN: AtomicBool = AtomicBool::new(false);

/// Whether free roam has begun asking the story to leave.
pub fn begun() -> bool {
    BEGUN.load(Ordering::Acquire)
}

/// The player's own story runs and stays as it is, although the framework's hooks are in: from their
/// placing for a join from single player until the story is ended for it.
static LEFT_ALONE: AtomicBool = AtomicBool::new(false);

/// The player's own story is to be left alone (`true`), or ended from now on.
pub fn leave_alone(alone: bool) {
    LEFT_ALONE.store(alone, Ordering::Release);
}

/// Whether the player's own story is left alone.
pub fn left_alone() -> bool {
    LEFT_ALONE.load(Ordering::Acquire)
}

/// One byte, not 0 while a mission is under way: what the native `SET_MISSION_FLAG` writes
/// (`+0x3E95DD0`). The native's name is inferred, so the byte is only taken as a reason to be careful.
const MISSION_FLAG: u64 = 0x98F_84A8;

/// Whether the game says that a mission is under way; also when that cannot be read.
pub fn on_a_mission(image: &Image) -> bool {
    image.read::<1>(image.at(MISSION_FLAG)) != Some([0])
}

/// The number of the scene that plays, 0 without one: `_IS_CUTSCENE_PLAYING` takes it (`+0x4DA3590`) and then
/// looks, under a lock of the game's, whether that scene is there. Seen on 2026-12-30: 0 while a story loads,
/// 5 from the moment the loading screen gives way to the opening's scene. (`+0xA9ECAE0`, which the native looks
/// at first, stays set for the whole story and says nothing.)
const CUTSCENE: u64 = 0x800_2EDC;

/// Whether a cutscene plays, read from the game's memory; also when that cannot be read. From any
/// thread, without a native.
pub fn scene_plays(image: &Image) -> bool {
    image.read::<4>(image.at(CUTSCENE)) != Some([0; 4])
}

/// Whether the game may start the script `hash` by name: everything before free roam has
/// `begun`, afterwards only the story's own script (which also covers the framework's thread, a
/// copy of it), Photo Mode, a street event this game may host at `entry`
/// ([`super::events::may_start`]), and a script the development probe names
/// ([`crate::probe::allows`]; never on for players).
pub fn start_allowed(hash: u32, entry: u32, begun: bool) -> bool {
    !begun || tool(hash) || crate::probe::allows(hash) || super::events::may_start(hash, entry)
}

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

/// One script thread: its id and the hash of its script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Script {
    pub id: u32,
    pub hash: u32,
}

/// A script asked to exit, and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Asked {
    script: Script,
    at: Instant,
    /// Ended after [`GRACE`]: it did not leave when asked.
    ended: bool,
}

/// What to do with the live threads this frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Kept as they are: `story000` and the animation scripts (thread ids).
    pub keep: Vec<u32>,
    /// To ask to exit: not asked before.
    pub ask: Vec<Script>,
    /// To end: asked [`GRACE`] ago or longer and still alive.
    pub end: Vec<Script>,
    /// Of `end`, the ones ended for the first time (for the log).
    pub late: Vec<Script>,
    /// Asked earlier, still within [`GRACE`].
    pub waiting: usize,
    /// Asked earlier and gone now: they left as asked.
    pub left: Vec<Script>,
}

impl Plan {
    /// Whether no script but `story000` and the framework's is alive.
    pub fn clean(&self) -> bool {
        self.ask.is_empty() && self.end.is_empty() && self.waiting == 0
    }
}

/// Where free roam is: waiting for the player, settling, or keeping the story out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Isolation {
    ready_since: Option<Instant>,
    settled: bool,
    clean: u8,
    asked: Vec<Asked>,
}

/// What one frame did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    /// Scripts asked to exit this frame (their hashes).
    pub asked: Vec<u32>,
    /// Scripts that left after they were asked.
    pub left: Vec<u32>,
    /// Scripts ended this frame because they did not leave within [`GRACE`] of being asked.
    pub ended: Vec<u32>,
    /// Scripts ended at once because the game would not take the exit request.
    pub unasked: Vec<u32>,
    /// Whether the story is isolated after this frame.
    pub isolated: bool,
}

impl Isolation {
    pub const fn new() -> Self {
        Self {
            ready_since: None,
            settled: false,
            clean: 0,
            asked: Vec::new(),
        }
    }

    /// Whether free roam has begun: the player was ready for [`SETTLE`].
    pub fn settled(&self) -> bool {
        self.settled
    }

    /// Whether the last [`CLEAN_PASSES`] plans found nothing to ask, wait for or end.
    pub fn isolated(&self) -> bool {
        self.clean >= CLEAN_PASSES
    }

    /// Note this frame's readiness and when the game asked to take its loading screen down
    /// (`world_up_since`); true when the story should be kept out.
    pub fn settle(&mut self, ready: bool, world_up_since: Option<Instant>, now: Instant) -> bool {
        if self.settled {
            return true;
        }
        if world_up_since.is_some_and(|since| now.saturating_duration_since(since) >= AFTER_LOADING)
        {
            self.settled = true;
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

    /// Decide what to do with `threads` this frame, and remember what is asked. `owner` is the
    /// framework's thread.
    pub fn plan(&mut self, threads: &[script::Thread], owner: u32, now: Instant) -> Plan {
        let live: Vec<&script::Thread> = threads
            .iter()
            .filter(|t| t.id != 0 && t.id != owner && ALIVE.contains(&t.state))
            .collect();
        let alive = |s: &Script| live.iter().any(|t| t.id == s.id && t.hash == s.hash);
        let mut plan = Plan::default();
        self.asked.retain(|a| {
            let still = alive(&a.script);
            if !still && !a.ended {
                plan.left.push(a.script);
            }
            still
        });
        for thread in live.iter().copied() {
            if thread.kind == Kind::Animation
                || kept(thread.hash)
                || crate::gas_probe::keeps(thread.id)
            {
                plan.keep.push(thread.id);
                continue;
            }
            let script = Script {
                id: thread.id,
                hash: thread.hash,
            };
            match self.asked.iter_mut().find(|a| a.script == script) {
                None => {
                    self.asked.push(Asked {
                        script,
                        at: now,
                        ended: false,
                    });
                    plan.ask.push(script);
                }
                Some(asked) if now.saturating_duration_since(asked.at) >= GRACE => {
                    if !asked.ended {
                        asked.ended = true;
                        plan.late.push(script);
                    }
                    plan.end.push(script);
                }
                Some(_) => plan.waiting += 1,
            }
        }
        plan
    }

    /// Count a plan: clean when it found no script to ask, wait for or end.
    pub fn swept(&mut self, plan: &Plan) -> bool {
        self.clean = if plan.clean() {
            self.clean.saturating_add(1).min(CLEAN_PASSES)
        } else {
            0
        };
        self.isolated()
    }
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
    if index > MAX_PLAYER_INDEX {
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

/// One frame of free roam: wait for the world to be up (`world_up_since`: when the game asked to
/// take its loading screen down) or the player, then ask the story's scripts to leave and end the
/// ones that stay.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick` of thread `owner`), on the game's main
/// thread.
pub unsafe fn tick(
    image: &Image,
    verified: Verified,
    owner: u32,
    isolation: &mut Isolation,
    world_up_since: Option<Instant>,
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
    if !isolation.settle(ready, world_up_since, now) {
        return Ok(Pass::default());
    }
    BEGUN.store(true, Ordering::Release);
    let plan = isolation.plan(&script::threads(image), owner, now);
    let mut pass = Pass {
        left: plan.left.iter().map(|s| s.hash).collect(),
        ended: plan.late.iter().map(|s| s.hash).collect(),
        ..Pass::default()
    };
    let mut end = plan.end.clone();
    for script in &plan.ask {
        // SAFETY: the caller's promise; the request takes a thread id.
        if unsafe { script::request_exit(image, script.id) }.is_ok() {
            pass.asked.push(script.hash);
        } else {
            // The game would not take the request: end it now, as before there was one.
            pass.unasked.push(script.hash);
            end.push(*script);
        }
    }
    for script in end {
        // SAFETY: the caller's promise; TERMINATE_THREAD takes a thread id.
        unsafe { natives::call(image, natives::TERMINATE_THREAD, &[u64::from(script.id)]) };
        let ours = unsafe { script::lookup(image, owner) }.is_some_and(|t| {
            t.hash == script::HOST_SCRIPT_HASH
                && t.state == script::OWNED_STATE
                && t.priority == OWNED_PRIORITY
                && t.program != 0
        });
        if !ours {
            return Err(Error::Lost);
        }
    }
    pass.isolated = isolation.swept(&plan);
    Ok(pass)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MISSION: u32 = 0x72E7_3A29;
    const SHOP: u32 = 0x9866_AF61;
    const ANIMATION: u32 = 0xB407_AF85;
    const OWNER: u32 = 3;

    fn thread(id: u32, hash: u32, state: u32, kind: Kind) -> script::Thread {
        script::Thread {
            address: 0x1000 + u64::from(id),
            kind,
            id,
            hash,
            state,
            priority: 0,
            entry: 0,
            program: 1,
        }
    }

    fn mission(id: u32) -> script::Thread {
        thread(id, MISSION, 2, Kind::Program)
    }

    /// The prologue: the game's `story000`, the framework's copy, a mission, an animation script.
    fn prologue() -> Vec<script::Thread> {
        vec![
            thread(1, STORY_HASH, 2, Kind::Program),
            thread(OWNER, STORY_HASH, 1, Kind::Program),
            mission(5),
            thread(9, ANIMATION, 2, Kind::Animation),
        ]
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
    fn begins_only_after_settling_and_then_for_good() {
        let start = Instant::now();
        let mut isolation = Isolation::default();
        assert!(!isolation.settle(true, None, start));
        assert!(!isolation.settle(true, None, start + Duration::from_secs(1)));
        // A break starts the wait again.
        assert!(!isolation.settle(false, None, start + Duration::from_millis(1500)));
        assert!(!isolation.settle(true, None, start + Duration::from_secs(2)));
        assert!(!isolation.settle(true, None, start + Duration::from_millis(3900)));
        assert!(isolation.settle(true, None, start + Duration::from_secs(4)));
        // Settled stays settled, even when the checks would say otherwise.
        assert!(isolation.settle(false, None, start + Duration::from_secs(5)));
    }

    #[test]
    fn settles_half_a_second_after_the_game_asked_without_readiness() {
        let asked = Instant::now();
        let mut isolation = Isolation::default();
        assert!(!isolation.settle(false, Some(asked), asked));
        assert!(!isolation.settle(false, Some(asked), asked + Duration::from_millis(499)));
        assert!(isolation.settle(false, Some(asked), asked + AFTER_LOADING));
        // Settled stays settled.
        assert!(isolation.settle(false, None, asked + Duration::from_secs(1)));
    }

    #[test]
    fn readiness_alone_still_settles_after_its_time() {
        let start = Instant::now();
        let mut isolation = Isolation::default();
        assert!(!isolation.settle(true, None, start));
        assert!(!isolation.settle(true, None, start + AFTER_LOADING));
        assert!(isolation.settle(true, None, start + SETTLE));
    }

    #[test]
    fn keeps_the_story_script_the_owner_and_the_animation_scripts() {
        let now = Instant::now();
        let mut isolation = Isolation::default();
        let threads = [
            thread(1, STORY_HASH, 2, Kind::Program),
            thread(2, STORY_HASH, 1, Kind::Program), // a story000 in the other live state
            thread(OWNER, STORY_HASH, 1, Kind::Program),
            thread(9, ANIMATION, 2, Kind::Animation),
            thread(10, MISSION, 1, Kind::Animation), // the kind decides, not the hash
        ];
        // Over and over, well past the grace time: never asked, never ended.
        for seconds in [0, 5, 11, 60, 600] {
            let plan = isolation.plan(&threads, OWNER, now + Duration::from_secs(seconds));
            assert_eq!(plan.keep, vec![1, 2, 9, 10]);
            assert!(plan.ask.is_empty() && plan.end.is_empty(), "{plan:?}");
            assert!(plan.clean());
        }
    }

    #[test]
    fn a_mission_is_asked_once_and_ended_after_the_grace_time() {
        let now = Instant::now();
        let mut isolation = Isolation::default();
        let five = Script {
            id: 5,
            hash: MISSION,
        };
        let plan = isolation.plan(&prologue(), OWNER, now);
        assert_eq!(plan.ask, vec![five]);
        assert!(plan.end.is_empty());
        // Not asked again on the next passes, and not ended within the grace time.
        for at in [Duration::from_millis(16), Duration::from_millis(9_999)] {
            let plan = isolation.plan(&prologue(), OWNER, now + at);
            assert!(plan.ask.is_empty() && plan.end.is_empty(), "{plan:?}");
            assert_eq!(plan.waiting, 1);
            assert!(!plan.clean());
        }
        // Still there after the grace time: ended, and logged the first time only.
        let plan = isolation.plan(&prologue(), OWNER, now + GRACE);
        assert_eq!((plan.end.clone(), plan.late), (vec![five], vec![five]));
        let plan = isolation.plan(&prologue(), OWNER, now + GRACE + Duration::from_millis(16));
        assert_eq!((plan.end, plan.late), (vec![five], vec![]));
        // Gone once ended: not reported as having left.
        let gone = [prologue()[0], prologue()[1]];
        let plan = isolation.plan(&gone, OWNER, now + GRACE + Duration::from_secs(1));
        assert!(plan.left.is_empty() && plan.clean(), "{plan:?}");
    }

    #[test]
    fn a_mission_that_leaves_when_asked_is_not_ended() {
        let now = Instant::now();
        let mut isolation = Isolation::default();
        isolation.plan(&prologue(), OWNER, now);
        let gone = [prologue()[0], prologue()[1], prologue()[3]];
        let plan = isolation.plan(&gone, OWNER, now + Duration::from_secs(2));
        assert_eq!(
            plan.left,
            vec![Script {
                id: 5,
                hash: MISSION
            }]
        );
        assert!(plan.clean());
        // The same mission started again later (a new thread id) is asked again.
        let again = [prologue()[0], mission(14)];
        let plan = isolation.plan(&again, OWNER, now + Duration::from_secs(30));
        assert_eq!(
            plan.ask,
            vec![Script {
                id: 14,
                hash: MISSION
            }]
        );
        assert!(plan.left.is_empty());
    }

    #[test]
    fn dead_and_idless_threads_are_left_alone() {
        let mut isolation = Isolation::default();
        let threads = [
            thread(11, SHOP, 0, Kind::Program), // not running
            thread(12, SHOP, 3, Kind::Program), // ended already
            thread(0, SHOP, 2, Kind::Program),  // no id
            thread(13, SHOP, 2, Kind::Program),
        ];
        let plan = isolation.plan(&threads, OWNER, Instant::now());
        assert_eq!(plan.ask, vec![Script { id: 13, hash: SHOP }]);
        assert!(plan.keep.is_empty());
    }

    #[test]
    fn isolated_after_two_clean_plans_tolerating_the_story_script() {
        let now = Instant::now();
        let mut isolation = Isolation::default();
        let pass = |isolation: &mut Isolation, threads: &[script::Thread], s: u64| {
            let plan = isolation.plan(threads, OWNER, now + Duration::from_secs(s));
            isolation.swept(&plan)
        };
        assert!(
            !pass(&mut isolation, &prologue(), 0),
            "the mission is asked"
        );
        let only_story = [prologue()[0], prologue()[1], prologue()[3]];
        assert!(!pass(&mut isolation, &only_story, 1));
        assert!(pass(&mut isolation, &only_story, 2));
        assert!(pass(&mut isolation, &only_story, 3));
        // A mission that slips in anyway makes it not isolated until it is gone again.
        let back = [prologue()[0], prologue()[1], mission(20)];
        assert!(!pass(&mut isolation, &back, 4), "asked");
        assert!(!pass(&mut isolation, &back, 5), "waiting");
        assert!(!pass(&mut isolation, &only_story, 6));
        assert!(pass(&mut isolation, &only_story, 7));
    }

    #[test]
    fn only_the_story_script_starts_once_free_roam_has_begun() {
        for hash in [STORY_HASH, MISSION, SHOP, ANIMATION, 0] {
            assert!(start_allowed(hash, 0, false), "{hash:08X} before");
        }
        assert!(start_allowed(STORY_HASH, 0, true));
        for hash in [MISSION, SHOP, ANIMATION, 0] {
            assert!(!start_allowed(hash, 0, true), "{hash:08X} after");
        }
    }

    #[test]
    fn photo_mode_starts_and_stays_in_free_roam() {
        assert_eq!(crate::ui::list_menu::joaat("photomode"), PHOTO_MODE_HASH);
        assert!(start_allowed(PHOTO_MODE_HASH, 0, true));
        let mut isolation = Isolation::default();
        let threads = [thread(7, PHOTO_MODE_HASH, 1, Kind::Program)];
        let plan = isolation.plan(&threads, OWNER, Instant::now());
        assert_eq!(plan.keep, vec![7]);
        assert!(plan.ask.is_empty() && plan.end.is_empty());
    }
}
