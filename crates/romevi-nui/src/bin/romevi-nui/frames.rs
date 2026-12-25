// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When the engine's next frame starts: with one the game presents ([`romevi_nui::pace`]). The
//! engine asks for that while something on a page moves (its [`RefreshDriver`]; its own is a timer
//! that Windows rounds up to 64 a second, and a picture takes two of them).

use romevi_nui::{
    pace::{Load, Pace},
    shm,
};
use servo::RefreshDriver;
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

/// The most pictures a second of what the player has their hands on: the overlay, or a page with
/// the focus.
pub(super) const HANDS_ON: u32 = 144;
/// Of what is only looked at: a resource's page while the player plays, a toast.
pub(super) const LOOKED_AT: u32 = 60;
/// Of what shows nothing now.
pub(super) const UNSEEN: u32 = 30;
/// The game goes on telling of its frames this long after the engine last asked for one.
const GOES_ON: Duration = Duration::from_millis(250);

/// How long the main loop sleeps while it waits for the graphics card or a time of its own.
const NAP: Duration = Duration::from_millis(1);

/// Sleep for [`NAP`]: Windows' fine timer, which the waits for words do not have. Nothing spins.
pub(super) fn nap() {
    std::thread::sleep(NAP);
}

/// The processors' times, to see what was used since the last look.
#[derive(Default)]
struct Meter(Cell<Option<(Instant, u64, u64)>>);

impl Meter {
    /// What this program used and what nobody used since the last look; none the first time.
    fn look(&self, now: Instant) -> Option<Load> {
        use windows::Win32::{
            Foundation::FILETIME,
            System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes},
        };
        const PER_SECOND: f64 = 10_000_000.0;
        let units =
            |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
        let [mut made, mut ended, mut kernel, mut user, mut idle] = [FILETIME::default(); 5];
        // SAFETY: Windows writes into five times of ours; this process's own pseudo-handle.
        unsafe {
            GetSystemTimes(Some(&mut idle), None, None).ok()?;
            let own = GetCurrentProcess();
            GetProcessTimes(own, &mut made, &mut ended, &mut kernel, &mut user).ok()?;
        }
        let (used, idle) = (units(kernel) + units(user), units(idle));
        let (since, used_then, idle_then) = self.0.replace(Some((now, used, idle)))?;
        let time = now.saturating_duration_since(since).as_secs_f64() * PER_SECOND;
        let share = |now: u64, then: u64| now.saturating_sub(then) as f64 / time.max(1.0);
        Some(Load {
            used: share(used, used_then),
            idle: share(idle, idle_then),
        })
    }
}

/// The moment the game means by `at`, a time of [`shm::clock`]'s.
pub(super) fn moment(at: u64) -> Instant {
    let now = Instant::now();
    let gone = Duration::from_micros(shm::clock().saturating_sub(at));
    now.checked_sub(gone).unwrap_or(now)
}

type Start = Box<dyn Fn() + Send>;

pub(super) struct Frames {
    pace: RefCell<Pace>,
    /// What tells the engine that its frame starts.
    waiting: RefCell<Vec<Start>>,
    /// When it last asked.
    asked: Cell<Option<Instant>>,
    /// A frame has started whose picture is not made yet.
    started: Cell<bool>,
    meter: Meter,
    /// How long handing over the last picture took, when it came later.
    handing: Cell<Duration>,
}

impl RefreshDriver for Frames {
    fn observe_next_frame(&self, start: Start) {
        self.waiting.borrow_mut().push(start);
        self.asked.set(Some(Instant::now()));
    }
}

impl Frames {
    pub(super) fn new(limit: u32) -> Self {
        Self {
            pace: RefCell::new(Pace::new(limit)),
            waiting: RefCell::default(),
            asked: Cell::default(),
            started: Cell::default(),
            meter: Meter::default(),
            handing: Cell::default(),
        }
    }

    pub(super) fn limit(&self, limit: u32) {
        self.pace.borrow_mut().limit(limit);
    }

    fn waits(&self) -> bool {
        !self.waiting.borrow().is_empty()
    }

    /// The game presented a frame at `at`, heard of now; `room`: another picture may be made
    /// ([`Canvas::room`](super::Canvas::room)).
    pub(super) fn presented(&self, at: Instant, room: bool) {
        let mut pace = self.pace.borrow_mut();
        let begins = pace.presented(at, Instant::now(), self.waits() && room);
        if self.waits() && !room {
            pace.late();
        }
        drop(pace);
        if begins {
            self.start();
        }
    }

    fn start(&self) {
        self.started.set(true);
        for start in self.waiting.take() {
            start();
        }
    }

    /// Look at how the last while went, and go on without the game's word when it has not come.
    /// What there is to say of it, for the log.
    pub(super) fn turn(&self, now: Instant) -> Option<String> {
        let mut said = None;
        if self.pace.borrow().due(now) {
            let load = self.meter.look(now);
            let each = self.pace.borrow_mut().judge(now, load);
            said = each.map(|each| {
                let load = load.map_or(String::new(), |load| {
                    format!(
                        " ({:.1} processors used by it, {:.1} idle)",
                        load.used, load.idle
                    )
                });
                format!("a moving page is drawn with one in {each} presented frames now{load}")
            });
        }
        let alone = self.asked.get().map(|at| self.pace.borrow().alone(at));
        if self.waits() && alone.is_some_and(|at| now >= at) {
            self.start();
        }
        said
    }

    /// Whether the game is to tell of its frames.
    pub(super) fn wanted(&self, now: Instant) -> bool {
        let lately = |at: Instant| now.saturating_duration_since(at) < GOES_ON;
        self.waits() || self.asked.get().is_some_and(lately)
    }

    /// Whether a picture may be made at `now`.
    pub(super) fn may(&self, now: Instant) -> bool {
        self.started.get() || self.pace.borrow().next().is_none_or(|next| now >= next)
    }

    /// A picture was begun at `begun`, and the main loop's part of it is done now but for handing it
    /// over ([`Self::handed`]).
    pub(super) fn made(&self, begun: Instant) {
        self.started.set(false);
        let took = begun.elapsed() + self.handing.get();
        self.pace.borrow_mut().made(begun, took);
    }

    /// Handing over a picture that came later took this long.
    pub(super) fn handed(&self, took: Duration) {
        self.handing.set(took);
    }
}
