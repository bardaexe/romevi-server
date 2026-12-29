// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the process that minds the server does for its owner: starts the server again after a
//! crash, a few times and ever later, and takes the portal's orders while the server is down.
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use romevi_server::config::Settings;
use romevi_server::console::REGISTRY;
use romevi_server::identity::auth::portal::DEFAULT_PORTAL;
use romevi_server::panel::{
    desk::Desk,
    link::{Link, Takes},
    logs,
    order::{Order, Outcome, Refusal},
    settings::{Control, Restarts},
};
use romevi_server::portal::Portal;
use romevi_server::{info, warn};
use serde_json::{Value, json};

/// A server that ran this long had started: one that ends sooner did not.
const STARTED_AFTER: Duration = Duration::from_secs(30);
/// After more crashes than this within [`CRASHES_WITHIN`] the server stays down.
const MOST_CRASHES: usize = 5;
const CRASHES_WITHIN: Duration = Duration::from_secs(10 * 60);
/// The wait before the first start after a crash, doubled for each more.
const FIRST_PAUSE: Duration = Duration::from_secs(5);
/// How often the server's process and the orders are looked at.
const LOOK_EVERY: Duration = Duration::from_millis(200);
const SECONDS_PER_HOUR: u64 = 3600;

/// What the keeper is needed for, read from the files before anything starts.
pub(crate) struct Wanted {
    config: PathBuf,
    folder: PathBuf,
    /// With a license key and control from the portal on.
    portal: Option<Arc<Portal>>,
}

impl Wanted {
    /// What the configuration that begins at `config` needs a keeper for; none when it needs none
    /// or does not read: then the server says itself what is wrong.
    pub(crate) fn read(config: &Path) -> Option<Self> {
        let settings = Settings::look(config, &REGISTRY).ok()?;
        if settings.development {
            return None;
        }
        let control = Control::read(&settings.convars).ok()?;
        let restarts = Restarts::read(&settings.convars).ok()?;
        let key = settings.license_key.map(zeroize::Zeroizing::new)?;
        let portal = control
            .enabled
            .then(|| Portal::new(DEFAULT_PORTAL, &key).ok())
            .flatten()
            .map(Arc::new);
        (portal.is_some() || !restarts.at.is_empty()).then(|| Self {
            config: config.to_path_buf(),
            folder: settings.config_directory,
            portal,
        })
    }
}

/// How the server is, as the page reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Running,
    /// Down because someone stopped it.
    Stopped,
    /// Down after a crash, and started again soon.
    Pausing,
    /// Down after too many crashes.
    GivenUp,
    /// Down because it did not start.
    NotStarted,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Stopped => "stopped",
            Self::Pausing => "pausing",
            Self::GivenUp => "given_up",
            Self::NotStarted => "not_started",
        }
    }
}

struct Held {
    child: Option<Child>,
    phase: Phase,
    since: SystemTime,
    /// The exit code of the run before.
    code: Option<i32>,
    /// An order asked for a start.
    start: bool,
    /// An order ended the process: its end is no crash.
    ended: bool,
}

/// The state the loop and the orders share.
pub(crate) struct Keeper {
    held: Mutex<Held>,
    desk: Option<Desk>,
    link: Option<Link>,
    crashes: Mutex<Crashes>,
}

/// The crashes lately, and whether the server ever came up.
#[derive(Debug, Default)]
struct Crashes {
    at: VecDeque<Instant>,
    came_up: bool,
    /// Those of the hour (Unix seconds by 3600), for the figures.
    hour: (u64, u64),
}

/// What follows an end that nobody asked for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Follows {
    /// It never came up in this run of the keeper: end too, as whoever started it expects.
    End,
    /// Start again after this wait.
    Again(Duration),
    /// Stay down until an order.
    Wait,
}

impl Crashes {
    /// A server that ran for `ran` ended by itself at `now`.
    fn ended(&mut self, ran: Duration, now: Instant) -> Follows {
        if ran < STARTED_AFTER && self.at.is_empty() {
            return match self.came_up {
                true => Follows::Wait,
                false => Follows::End,
            };
        }
        self.came_up = true;
        self.at.push_back(now);
        while self
            .at
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) > CRASHES_WITHIN)
        {
            self.at.pop_front();
        }
        match self.at.len() {
            most if most > MOST_CRASHES => Follows::Wait,
            many => Follows::Again(FIRST_PAUSE * (1 << (many - 1))),
        }
    }
}

impl Keeper {
    /// The keeper that `wanted` asks for, with its link to the portal and its log in files.
    pub(crate) fn begin(wanted: Wanted) -> Arc<Self> {
        if let Err(error) = logs::keep(&wanted.folder) {
            warn!("server", "the log is not kept in files: {error}");
        }
        let link = wanted.portal.map(|portal| Link {
            portal,
            config: wanted.config.clone(),
            registry: &REGISTRY,
        });
        let keeper = Arc::new(Self {
            held: Mutex::new(Held {
                child: None,
                phase: Phase::Stopped,
                since: SystemTime::now(),
                code: None,
                start: false,
                ended: false,
            }),
            desk: Desk::of(&wanted.config, &REGISTRY).ok(),
            link: link.clone(),
            crashes: Mutex::default(),
        });
        if let Some(link) = link {
            let taker = Arc::clone(&keeper) as Arc<dyn Takes>;
            if let Err(error) = link.keep(taker) {
                warn!(
                    "portal",
                    "the portal cannot start this server again: {error}"
                );
            }
        }
        keeper
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn enter(held: &mut Held, phase: Phase) {
        (held.phase, held.since) = (phase, SystemTime::now());
    }

    /// Runs the server until it ends: its exit code, when it has one, and how long it ran.
    pub(crate) fn run(&self, server: &mut Command) -> std::io::Result<(Option<i32>, Duration)> {
        let began = Instant::now();
        {
            let mut held = self.held();
            held.child = Some(server.spawn()?);
            (held.start, held.ended) = (false, false);
            Self::enter(&mut held, Phase::Running);
        }
        loop {
            thread::sleep(LOOK_EVERY);
            let mut held = self.held();
            let status = match held.child.as_mut() {
                Some(child) => child.try_wait()?,
                None => return Ok((None, began.elapsed())),
            };
            if let Some(status) = status {
                held.child = None;
                held.code = status.code();
                return Ok((status.code(), began.elapsed()));
            }
        }
    }

    /// The server came up in the run that just ended for a restart or a stop.
    pub(crate) fn came_up(&self) {
        let mut crashes = self.crashes.lock().unwrap_or_else(|e| e.into_inner());
        crashes.came_up = true;
        crashes.at.clear();
    }

    /// The server ended by itself after `ran`: what follows.
    pub(crate) fn ended(&self, ran: Duration) -> Follows {
        if self.held().ended {
            return Follows::Wait;
        }
        let mut crashes = self.crashes.lock().unwrap_or_else(|e| e.into_inner());
        let follows = crashes.ended(ran, Instant::now());
        if follows != Follows::End && ran >= STARTED_AFTER {
            let hour = seconds(SystemTime::now()) / SECONDS_PER_HOUR;
            crashes.hour = match crashes.hour {
                (of, count) if of == hour => (hour, count + 1),
                _ => (hour, 1),
            };
            self.tell_crashes(crashes.hour);
        }
        follows
    }

    /// The hour's crashes, for the portal's figures, sent beside the work.
    fn tell_crashes(&self, (hour, crashes): (u64, u64)) {
        let Some(link) = self.link.clone() else {
            return;
        };
        thread::spawn(move || {
            link.send_figures(vec![json!({ "hour": hour, "crashes": crashes })]);
        });
    }

    /// Waits before the next start; false when the program is `asked` to end meanwhile.
    pub(crate) fn pause(&self, wait: Duration, asked: &AtomicBool) -> bool {
        info!(
            "server",
            "the server ended by an error; it is started again in {} seconds",
            wait.as_secs()
        );
        self.until(Phase::Pausing, Some(wait), asked)
    }

    /// Waits until an order starts the server; false when the program is `asked` to end.
    pub(crate) fn wait(&self, ran: Duration, stopped: bool, asked: &AtomicBool) -> bool {
        let phase = match stopped || self.held().ended {
            true => Phase::Stopped,
            false if ran < STARTED_AFTER => Phase::NotStarted,
            false => Phase::GivenUp,
        };
        match phase {
            Phase::Stopped => info!("server", "the server is down until the portal starts it"),
            Phase::NotStarted => warn!(
                "server",
                "the server did not start; see above why. It is down until the portal starts it"
            ),
            _ => warn!(
                "server",
                "the server crashed {MOST_CRASHES} times in {} minutes; it is down until the portal starts it",
                CRASHES_WITHIN.as_secs() / 60
            ),
        }
        self.until(phase, None, asked)
    }

    fn until(&self, phase: Phase, wait: Option<Duration>, asked: &AtomicBool) -> bool {
        let began = Instant::now();
        Self::enter(&mut self.held(), phase);
        loop {
            if asked.load(Ordering::Acquire) {
                return false;
            }
            if self.held().start || wait.is_some_and(|wait| began.elapsed() >= wait) {
                return true;
            }
            thread::sleep(LOOK_EVERY);
        }
    }

    /// `power.start`: also what a restart is while the server is down.
    fn start(&self, who: &str) -> Outcome {
        let mut held = self.held();
        if held.phase == Phase::Running {
            return Err(Refusal::failed(
                "the server's process runs but does not answer the portal; wait a moment, or end it",
            ));
        }
        held.start = true;
        drop(held);
        // Someone looked at it: the count begins anew.
        self.came_up();
        info!("server", "{who} started the server from the portal");
        Ok(json!({}))
    }

    /// `power.kill`: ends a server that no longer answers, without its last save.
    fn kill(&self, who: &str) -> Outcome {
        let mut held = self.held();
        let Some(child) = held.child.as_mut() else {
            return Err(Refusal::missing("the server is down already"));
        };
        child.kill()?;
        held.ended = true;
        warn!("server", "{who} ended the server's process from the portal");
        Ok(json!({}))
    }
}

impl Takes for Keeper {
    fn part(&self) -> &'static str {
        "keeper"
    }

    fn state(&self) -> Option<Value> {
        let held = self.held();
        Some(json!({
            "phase": held.phase.name(),
            "since": seconds(held.since),
            "code": held.code,
        }))
    }

    fn carry_out(&self, order: &Order) -> Outcome {
        match order.kind.as_str() {
            "power.start" | "power.restart" => self.start(&order.by.name),
            "power.kill" => self.kill(&order.by.name),
            _ => self
                .desk
                .as_ref()
                .and_then(|desk| desk.answer(order))
                .unwrap_or_else(|| Err(Refusal::unavailable("the server is down"))),
        }
    }
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(600);

    #[test]
    fn a_server_that_never_came_up_ends_the_keeper_too() {
        let mut crashes = Crashes::default();
        let soon = Duration::from_secs(1);
        assert_eq!(crashes.ended(soon, Instant::now()), Follows::End);
        crashes.came_up = true;
        assert_eq!(crashes.ended(soon, Instant::now()), Follows::Wait);
    }

    #[test]
    fn crashes_are_followed_by_ever_later_starts_and_then_by_none() {
        let mut crashes = Crashes::default();
        let now = Instant::now();
        for seconds in [5, 10, 20, 40, 80] {
            let again = Follows::Again(Duration::from_secs(seconds));
            assert_eq!(crashes.ended(LONG, now), again);
        }
        assert_eq!(crashes.ended(LONG, now), Follows::Wait);
        // Old crashes no longer count.
        let later = now + CRASHES_WITHIN + Duration::from_secs(1);
        assert_eq!(crashes.ended(LONG, later), Follows::Again(FIRST_PAUSE));
    }

    #[test]
    fn a_start_that_fails_right_after_a_crash_counts_as_one_more() {
        let mut crashes = Crashes::default();
        let now = Instant::now();
        crashes.ended(LONG, now);
        let soon = Duration::from_secs(1);
        assert_eq!(crashes.ended(soon, now), Follows::Again(FIRST_PAUSE * 2));
    }
}
