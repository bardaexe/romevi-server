// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Keeping the host running: how it is judged, when it is ended and started again, and how long a
//! start waits.

use std::{
    collections::VecDeque,
    sync::{atomic::Ordering, mpsc},
    time::{Duration, Instant},
};

use romevi_nui::ipc::ToHost;
use romevi_session::packet::ToServer;

use super::process::{Nui, Out, nui};

/// Failures in [`RESTART_WINDOW`] after which the next start waits ([`Backoff`]).
const RESTARTS: usize = 5;

const RESTART_WINDOW: Duration = Duration::from_secs(600);

/// The first wait, doubled with each failure after it, up to [`BACKOFF_MOST`].
const BACKOFF_FIRST: Duration = Duration::from_secs(60);

const BACKOFF_MOST: Duration = Duration::from_secs(300);

/// A host that ran this long clears the failures and the wait.
const CLEARS: Duration = Duration::from_secs(300);

/// How long a host may take to say its first word, and to finish its loop's first turn.
const FIRST_ALIVE: Duration = Duration::from_secs(60);

/// No word at all for this long: the host gets no processor time, or all of it froze.
const SILENT: Duration = Duration::from_secs(45);

/// Words come, but the host's main loop has not turned for this long: it is stuck.
const STALLED: Duration = Duration::from_secs(20);

/// A loop that has not turned for this long is slow: a line in the log every [`SLOW_EVERY`],
/// with its step, so a starved host can be told from a stuck one.
pub(super) const SLOW: Duration = Duration::from_secs(3);

/// How often a host says that it runs.
const SPEAKS_EVERY: Duration = Duration::from_secs(1);

pub(super) const SLOW_EVERY: Duration = Duration::from_secs(10);

/// Pages arrive one after another as they download (one a turn of the session): the host is
/// started, or started again for the network, once none has come for [`SETTLE`], or after
/// [`SETTLE_MOST`] of them, so that a server's pages make one start, not one each.
pub(super) const SETTLE: Duration = Duration::from_millis(300);

/// How long each look for more pages arriving waits.
pub(super) const ARRIVAL_WAIT: Duration = Duration::from_millis(50);

/// How long each look for the pages' host being set waits.
const HOST_WAIT: Duration = Duration::from_millis(10);

pub(super) const SETTLE_MOST: Duration = Duration::from_secs(3);

/// A host still starting (it has not said it runs yet) is not ended to be started again for
/// the network, unless it takes this long.
pub(super) const STARTING: Duration = Duration::from_secs(10);

/// How long a host asked to quit has before it is ended.
pub(super) const QUIT: Duration = Duration::from_secs(2);

/// Pages arriving, and whether they have stopped.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Arrivals {
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Arrivals {
    pub(super) fn arrived(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    /// Some arrived that nothing has been done about yet.
    pub(super) fn waiting(&self) -> bool {
        self.first.is_some()
    }

    /// None came for [`SETTLE`], or they have been coming for [`SETTLE_MOST`] (or none came).
    pub(super) fn settled(&self, now: Instant) -> bool {
        match (self.first, self.last) {
            (Some(first), Some(last)) => {
                now.saturating_duration_since(last) >= SETTLE
                    || now.saturating_duration_since(first) >= SETTLE_MOST
            }
            _ => true,
        }
    }
}

/// Whether the host running is to be started again for the network: a page shown lists sites
/// (`wanted`), the host was started without it (`has`), the pages stopped arriving, and the
/// host is not still starting (it said it runs: `ready`; or it has run for [`STARTING`]).
pub(super) fn restart_for_network(
    wanted: bool,
    has: bool,
    arrivals: &Arrivals,
    ready: bool,
    running: Duration,
    now: Instant,
) -> bool {
    wanted && !has && arrivals.waiting() && arrivals.settled(now) && (ready || running >= STARTING)
}

/// Before a host starts: wait while pages are arriving (they are in `Nui::pages` already, and
/// the start shows them all), keeping every other word for the host in `backlog`. `arrivals`
/// is what came before. `false`: the game closed the pages.
pub(super) fn settle(
    outbox: &mpsc::Receiver<Out>,
    backlog: &mut VecDeque<Out>,
    arrivals: Arrivals,
) -> bool {
    settle_on(outbox, backlog, arrivals, Instant::now, || {
        outbox.recv_timeout(ARRIVAL_WAIT)
    })
}

/// [`settle`] on a clock and a wait of its own: `now` tells the time, `wait` waits a while for
/// the next word (the outbox's, for [`ARRIVAL_WAIT`]), so a test can drive it without waiting.
pub(super) fn settle_on(
    outbox: &mpsc::Receiver<Out>,
    backlog: &mut VecDeque<Out>,
    mut arrivals: Arrivals,
    mut now: impl FnMut() -> Instant,
    mut wait: impl FnMut() -> Result<Out, mpsc::RecvTimeoutError>,
) -> bool {
    loop {
        // What is queued already counts first.
        loop {
            match outbox.try_recv() {
                Ok(Out::Page(_)) => arrivals.arrived(now()),
                Ok(other) => backlog.push_back(other),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            }
        }
        if arrivals.settled(now()) {
            return true;
        }
        match wait() {
            Ok(Out::Page(_)) => arrivals.arrived(now()),
            Ok(other) => backlog.push_back(other),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return false,
        }
    }
}

/// What the supervisor heard from a host, for [`judge`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Heard {
    /// When its last "alive" came, counted from its start; `None`: none yet.
    word: Option<Duration>,
    /// How long ago its main loop had last finished a turn, as of that word.
    turned: Duration,
    /// The step its loop was in: `start` until its first turn is done; empty from an older
    /// host, whose word is itself a turn.
    step: String,
    /// When the first word after its loop's first turn came, counted from its start.
    pub(super) up: Option<Duration>,
    /// Why its words can no longer be read, if so.
    pub(super) broken: Option<String>,
    /// It said it understands [`ToHost::ViewSeen`].
    pub(super) views_seen: bool,
}

impl Heard {
    /// Its "alive" word, `at` this long after the start.
    pub(super) fn said(&mut self, at: Duration, alive: romevi_nui::ipc::FromHost) {
        if let romevi_nui::ipc::FromHost::Alive {
            turned_ms,
            phase,
            views_seen,
        } = alive
        {
            self.views_seen = views_seen;
            self.alive(at, turned_ms, phase);
        }
    }

    /// An "alive" `at` this long after the start.
    pub(super) fn alive(&mut self, at: Duration, turned_ms: u64, phase: String) {
        self.word = Some(at);
        self.turned = Duration::from_millis(turned_ms);
        if phase != "start" && self.up.is_none() {
            self.up = Some(at);
        }
        self.step = phase;
    }

    /// The step, as the log says it.
    pub(super) fn step(&self) -> &str {
        if self.step.is_empty() {
            "(not said: an older host)"
        } else {
            &self.step
        }
    }
}

impl Nui {
    /// What the host running said, `running` this long after its start: whether it answers, and
    /// whether it understands [`ToHost::ViewSeen`].
    pub(super) fn heard_now(&self, heard: &Heard, running: Duration) {
        self.answers
            .store(answers(heard, running), Ordering::Release);
        self.views_seen.store(heard.views_seen, Ordering::Release);
    }

    /// The host ended: nothing it was given holds any more, and the next one says anew what it
    /// understands.
    pub(super) fn host_gone(&self) {
        self.answers.store(false, Ordering::Release);
        self.views_seen.store(false, Ordering::Release);
    }
}

/// How a host is doing, by [`judge`].
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Health {
    /// Not yet up, within its time.
    Starting,
    /// Up; its main loop last turned `age` ago (as of its last word).
    Running { age: Duration },
    /// To be ended, for this reason.
    Stopped(String),
}

/// Seconds with one decimal, for the log.
pub(super) fn seconds(time: Duration) -> String {
    format!("{:.1}", time.as_secs_f64())
}

/// How a host that has `running` since its start is doing, by what was `heard`. The two
/// silences are told apart: no word at all ([`SILENT`]) is a host that gets no processor time
/// or froze whole; words with a loop that has not turned ([`STALLED`]) is a host whose main
/// loop is stuck in a step. A host has [`FIRST_ALIVE`] for its first word and its first turn.
pub(super) fn judge(heard: &Heard, running: Duration) -> Health {
    if let Some(why) = &heard.broken {
        return Health::Stopped(format!("the host's words cannot be read ({why})"));
    }
    let Some(word) = heard.word else {
        return if running > FIRST_ALIVE {
            Health::Stopped(format!(
                "the host said nothing in the {} s after its start: it got no processor time or \
                 froze while starting",
                FIRST_ALIVE.as_secs()
            ))
        } else {
            Health::Starting
        };
    };
    let silent = running.saturating_sub(word);
    if silent > SILENT {
        return Health::Stopped(format!(
            "the host got no processor time or froze: no word from it for {} s (its main loop \
             was last in step {})",
            seconds(silent),
            heard.step()
        ));
    }
    if heard.up.is_none() {
        return if heard.turned > FIRST_ALIVE {
            Health::Stopped(format!(
                "the host did not finish starting in {} s: it speaks, but its main loop never \
                 turned (step start)",
                seconds(heard.turned)
            ))
        } else {
            Health::Starting
        };
    }
    if heard.turned > STALLED {
        return Health::Stopped(format!(
            "the host's main loop stopped for {} s while {}",
            seconds(heard.turned),
            heard.step()
        ));
    }
    Health::Running { age: heard.turned }
}

/// Whether a host that has `running` since its start takes input, by what was `heard`: its loop
/// has turned, and nothing kept it for longer than [`SLOW`].
pub(super) fn answers(heard: &Heard, running: Duration) -> bool {
    let silent = heard.word.map(|word| running.saturating_sub(word));
    heard.up.is_some()
        && heard.broken.is_none()
        && heard.turned <= SLOW
        // It speaks once a second.
        && silent.is_some_and(|silent| silent <= SLOW + SPEAKS_EVERY)
}

/// Why a host failed: counted for the [`Backoff`]. Exits are told apart by when they came, as a
/// driver that cannot start the engine in the sandbox ends it while it starts, again and again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    /// It ended with `code` `after` its start, before its main loop's first turn.
    EarlyExit { code: u32, after: Duration },
    /// It ended with `code` while it ran.
    Exit { code: u32 },
    /// Anything else: it stopped answering, a page hung, its pipe broke.
    Other(String),
}

impl Failure {
    /// A host that ended with `code`, `after` its start; `up`: its loop had turned.
    pub(super) fn exited(code: u32, up: bool, after: Duration) -> Failure {
        if up {
            Failure::Exit { code }
        } else {
            Failure::EarlyExit { code, after }
        }
    }

    /// As the log says it.
    pub(super) fn describe(&self) -> String {
        let code = |code: u32| match exit_name(code) {
            Some(name) => format!("code {code:#x}: {name}"),
            None => format!("code {code:#x}"),
        };
        match self {
            Failure::EarlyExit { code: c, after } => format!(
                "the host failed to start: it ended ({}) {} s after its start, before its first \
                 turn",
                code(*c),
                seconds(*after)
            ),
            Failure::Exit { code: exit_code } => format!("the host ended ({})", code(*exit_code)),
            Failure::Other(reason) => reason.clone(),
        }
    }
}

/// What an exit code of the host says, when it is one worth naming.
fn exit_name(code: u32) -> Option<&'static str> {
    Some(match code {
        0xc000_0008 => {
            "a closed handle was used, which strict handle checks end the host for (seen with \
             NVIDIA's OpenGL driver while it starts)"
        }
        0xc000_0005 => "an access violation",
        0xc000_0017 | 0xc000_012d => "out of memory (the host may commit 2 GiB)",
        0xc000_00fd => "a stack overflow",
        0xc000_0409 => "the host stopped itself (a fail-fast, or a panic that aborts)",
        0xc000_013a => "it was interrupted",
        _ => return None,
    })
}

/// The failures that make the next start wait: [`RESTARTS`] in [`RESTART_WINDOW`] wait
/// [`BACKOFF_FIRST`], each failure after that twice as long, up to [`BACKOFF_MOST`]. A host that
/// ran [`CLEARS`] clears both. The pages are never off for good this way (only a host that
/// cannot be started at all is).
#[derive(Debug, Default)]
pub(super) struct Backoff {
    failures: VecDeque<Instant>,
    /// The last wait given, while it holds.
    wait: Option<Duration>,
}

impl Backoff {
    /// A host ended after running `ran`, whatever the reason.
    pub(super) fn ended(&mut self, ran: Duration) {
        if ran >= CLEARS {
            self.failures.clear();
            self.wait = None;
        }
    }

    /// A host failed at `now`: how long to wait before the next start (`None`: start at once).
    pub(super) fn failed(&mut self, now: Instant) -> Option<Duration> {
        self.failures
            .retain(|at| now.saturating_duration_since(*at) < RESTART_WINDOW);
        self.failures.push_back(now);
        if self.failures.len() < RESTARTS {
            return None;
        }
        let wait = self
            .wait
            .map_or(BACKOFF_FIRST, |wait| (wait * 2).min(BACKOFF_MOST));
        self.wait = Some(wait);
        Some(wait)
    }

    /// The failures counted now (in the window as of the last failure).
    pub(super) fn count(&self) -> usize {
        self.failures.len()
    }
}

/// Whether a word for the host is input (pointer, buttons, wheel, keys): worth nothing to a
/// host started later.
fn is_input(message: &ToHost) -> bool {
    matches!(
        message,
        ToHost::MouseMove { .. }
            | ToHost::MouseButton { .. }
            | ToHost::Wheel { .. }
            | ToHost::Key { .. }
    )
}

/// Wait `time` before the next start, keeping the words for the host in `backlog` (but input,
/// and what an earlier host asked for). `false`: the game closed the pages.
pub(super) fn rest(
    outbox: &mpsc::Receiver<Out>,
    backlog: &mut VecDeque<Out>,
    time: Duration,
) -> bool {
    let until = Instant::now() + time;
    backlog.retain(|out| !matches!(out, Out::Say(message) if is_input(message)));
    let keep = |out: Out, backlog: &mut VecDeque<Out>| match out {
        // In `Nui::pages` (or the DUIs) already: the next start shows it.
        Out::Page(_)
        | Out::View(_)
        | Out::Seen(_)
        | Out::Sound
        | Out::File { .. }
        | Out::Hung { .. } => {}
        Out::Say(message) if is_input(&message) => {}
        other => backlog.push_back(other),
    };
    loop {
        // What is queued already first, however short the wait.
        loop {
            match outbox.try_recv() {
                Ok(out) => keep(out, backlog),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            }
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        match outbox.recv_timeout(left) {
            Ok(out) => keep(out, backlog),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return false,
        }
    }
}

/// Why a host's run ended.
pub(super) enum Ended {
    /// To start one with the network a page needs: not counted.
    Restart,
    /// It crashed, hung or had a page that did: counted.
    Failed(Failure),
    /// It cannot be started here.
    Off(String),
    /// The game closed the pages.
    Closed,
}

/// Keep a host running for the game, starting it again when it fails.
pub(super) fn supervise(
    program: &std::path::Path,
    outbox: &mpsc::Receiver<Out>,
    called: &mpsc::Sender<ToServer>,
) {
    super::process::raise_this_thread("the thread that talks to the host");
    // `NUI` is set when `launch` returns, a moment after this thread starts.
    let nui = loop {
        if let Some(nui) = nui() {
            break nui;
        }
        std::thread::sleep(HOST_WAIT);
    };
    let mut backoff = Backoff::default();
    // Words for the host that came while none ran.
    let mut backlog: VecDeque<Out> = VecDeque::new();
    // The first page started the pages: more are likely on their way.
    let mut arrivals = Arrivals::default();
    arrivals.arrived(Instant::now());
    let mut run = 0u64;
    loop {
        // One start for every page that arrives in a row, not one each.
        if !settle(outbox, &mut backlog, std::mem::take(&mut arrivals)) {
            return;
        }
        run += 1;
        // The player's choice, read at each start. (A fallback for a driver that cannot start
        // with the checks on would be decided here, from the `Failure::EarlyExit`s below.)
        let strict = crate::platform::settings::pages_strict_handles();
        let started = Instant::now();
        let ended = nui.run(program, outbox, &mut backlog, called, run, strict);
        backoff.ended(started.elapsed());
        // Whatever the pages showed and held goes with the host (ended by now: see
        // `launch::Host`'s Drop).
        nui.host_gone();
        nui.picture.write(1, 1, false, &[0; 4]);
        // Their resources hear it: the pages of the next host start afresh.
        nui.take_back("their host ended", Instant::now());
        if let Ok(mut polled) = nui.polled.lock() {
            polled.size = (0, 0);
            polled.world = super::world_input::Pointing::default();
        }
        match ended {
            Ended::Restart => {}
            Ended::Closed => return,
            Ended::Off(reason) => {
                tracing::warn!("pages (NUI) are off: {reason}");
                return;
            }
            Ended::Failed(failure) => {
                let reason = failure.describe();
                match backoff.failed(Instant::now()) {
                    None => tracing::warn!("pages (NUI): {reason}; starting them again"),
                    Some(wait) => {
                        tracing::warn!(
                            "pages (NUI): {reason}; they failed {} times in ten minutes, so the \
                             next try is in {} s (a host that then runs five minutes clears this)",
                            backoff.count(),
                            wait.as_secs()
                        );
                        if !rest(outbox, &mut backlog, wait) {
                            return;
                        }
                        tracing::info!("pages (NUI): trying again after the wait");
                    }
                }
            }
        }
    }
}
