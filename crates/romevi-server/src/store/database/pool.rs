// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The connections to the resources' database: a thread for each, which connects when there is
//! work, does one job at a time and connects again after its connection broke. Jobs begin in the
//! order they were given; one a thread waits for in place ([`Database::now`]) goes first.
//!
//! A job is never done twice: when the connection breaks under one, whoever gave it hears so,
//! because nobody can say how far the database got. While the database cannot be reached, jobs
//! fail at once with the reason, and it is tried again every [`AGAIN`].

use super::{Fault, Job, Kind, Link, MAX_LENGTH, NoLink, Options, Statement, Value, text};
use anyhow::Context;
use serde_json::Value as Json;
use std::{
    collections::VecDeque,
    panic::AssertUnwindSafe,
    sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError},
    time::{Duration, Instant},
};

/// How long after a failed connection no new one is tried.
const AGAIN: Duration = Duration::from_secs(3);
/// A connection that lay idle this long is asked for an answer before it gets work: the
/// database, or a router between, may have closed it.
const IDLE: Duration = Duration::from_secs(30);
/// The most jobs that wait for a connection.
const MAX_WAITING: usize = 4096;
/// How long the server's start waits for a database that does not answer yet.
const START_WITHIN: Duration = Duration::from_secs(30);

/// The answer to a job.
type Answer = Result<Json, Fault>;
/// Makes a connection.
type Connect = dyn Fn() -> Result<Box<dyn Link>, NoLink> + Send + Sync;
/// Told whenever an answer is there.
type Wake = Box<dyn Fn() + Send + Sync>;

/// What a job's giver holds: its answer, once.
#[derive(Clone, Default)]
pub(crate) struct Ticket(Arc<(Mutex<Option<Answer>>, Condvar)>);

impl Ticket {
    /// The answer, if it is there; it is given once.
    pub(crate) fn take(&self) -> Option<Answer> {
        self.answer().take()
    }

    /// Waits for the answer.
    fn wait(&self) -> Answer {
        let mut answer = self.answer();
        loop {
            if let Some(answer) = answer.take() {
                return answer;
            }
            let changed = self.0.1.wait(answer);
            answer = changed.unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn answer(&self) -> MutexGuard<'_, Option<Answer>> {
        self.0.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn settle(&self, answer: Answer) {
        *self.answer() = Some(answer);
        self.0.1.notify_all();
    }
}

/// A job whose thread panicked under it still gets an answer.
struct Asked {
    job: Job,
    ticket: Ticket,
    answered: bool,
}

impl Asked {
    fn answer(mut self, answer: Answer) {
        self.answered = true;
        self.ticket.settle(answer);
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        if !self.answered {
            let why = "the server stopped before the database answered";
            self.ticket.settle(Err(Fault::Lost(why.to_owned())));
        }
    }
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Asked>,
    /// Threads that run, and those with a connection.
    threads: usize,
    connected: usize,
    /// Jobs under way.
    busy: usize,
    /// The database could not be reached: why, and when it is tried again.
    down: Option<(NoLink, Instant)>,
    /// The server stops: what waits is done, and nothing new is taken.
    stopping: bool,
    statements: u64,
    slowest: Duration,
    last_error: Option<String>,
}

struct Desk {
    state: Mutex<State>,
    changed: Condvar,
    wake: OnceLock<Wake>,
    limit: Duration,
    place: String,
}

impl Desk {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        let changed = self.changed.wait(state);
        changed.unwrap_or_else(PoisonError::into_inner)
    }
}

/// How the resources' database is, for the console and the panel.
#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct Status {
    pub kind: Kind,
    /// Where it is, without the password.
    pub place: String,
    /// Whether it answered last.
    pub connected: bool,
    pub connections: usize,
    /// Jobs under way and jobs that wait for a connection.
    pub running: usize,
    pub waiting: usize,
    /// Since the server started.
    pub statements: u64,
    pub slowest_ms: u64,
    pub last_error: Option<String>,
}

/// The resources' database.
pub(crate) struct Database {
    desk: Arc<Desk>,
    options: Options,
}

impl Database {
    /// The database `options` describe; connections are made when there is work.
    pub(crate) fn new(options: Options) -> anyhow::Result<Arc<Self>> {
        let theirs = options.clone();
        Self::with(options, Arc::new(move || connect(&theirs)))
    }

    /// The same, with connections made by `connect`.
    pub(super) fn with(options: Options, connect: Arc<Connect>) -> anyhow::Result<Arc<Self>> {
        let desk = Arc::new(Desk {
            state: Mutex::default(),
            changed: Condvar::new(),
            wake: OnceLock::new(),
            limit: options.limit,
            place: options.place(),
        });
        // Dropped on a failure below, it ends the threads already started.
        let database = Arc::new(Self {
            desk: Arc::clone(&desk),
            options,
        });
        for _ in 0..database.options.connections {
            let (desk, connect) = (Arc::clone(&desk), Arc::clone(&connect));
            desk.state().threads += 1;
            std::thread::Builder::new()
                .name("romevi-database".into())
                .spawn(move || Thread { desk }.work(&*connect))
                .context("starting the database's threads")?;
        }
        Ok(database)
    }

    pub(crate) fn kind(&self) -> Kind {
        self.options.kind
    }

    pub(crate) fn options(&self) -> &Options {
        &self.options
    }

    /// Who hears that an answer is there, from any thread; the first given stays.
    pub(crate) fn when_answered(&self, wake: impl Fn() + Send + Sync + 'static) {
        let _ = self.desk.wake.set(Box::new(wake));
    }

    /// Gives `job` to the next free connection; never waits.
    pub(crate) fn ask(&self, job: Job) -> Ticket {
        self.give(job, false)
    }

    /// Does `job` while the caller waits.
    pub(crate) fn now(&self, job: Job) -> Answer {
        self.give(job, true).wait()
    }

    fn give(&self, job: Job, first: bool) -> Ticket {
        let ticket = Ticket::default();
        if let Err(why) = allowed(self.options.kind, &job) {
            ticket.settle(Err(Fault::Refused(why)));
            return ticket;
        }
        let mut state = self.desk.state();
        let none = if state.stopping {
            Some("the server is stopping".to_owned())
        } else if state.waiting.len() >= MAX_WAITING {
            Some(format!(
                "{MAX_WAITING} statements wait for the database already"
            ))
        } else {
            None
        };
        if let Some(why) = none {
            drop(state);
            ticket.settle(Err(Fault::Refused(why)));
            return ticket;
        }
        let asked = Asked {
            job,
            ticket: ticket.clone(),
            answered: false,
        };
        if first {
            state.waiting.push_front(asked);
        } else {
            state.waiting.push_back(asked);
        }
        drop(state);
        self.desk.changed.notify_one();
        ticket
    }

    /// Waits until the database answers, for the server's start; the error says what is wrong
    /// with the settings, or that it did not answer in time.
    pub(crate) fn ready(&self) -> anyhow::Result<()> {
        let until = Instant::now() + START_WITHIN;
        let mut told = false;
        loop {
            let probe = Statement::new("SELECT 1", Vec::new());
            let Err(fault) = self.now(Job::One(super::Wants::First, probe)) else {
                return Ok(());
            };
            let lasting = {
                let state = self.desk.state();
                state.down.as_ref().is_some_and(|(link, _)| link.lasting)
            };
            if lasting || Instant::now() >= until {
                anyhow::bail!("{}: {}", self.desk.place, fault.message());
            }
            if !std::mem::replace(&mut told, true) {
                warn!(
                    "server",
                    "waiting up to {} seconds for the database ({}): {}",
                    START_WITHIN.as_secs(),
                    self.desk.place,
                    fault.message()
                );
            }
            std::thread::sleep(AGAIN);
        }
    }

    pub(crate) fn status(&self) -> Status {
        let state = self.desk.state();
        Status {
            kind: self.options.kind,
            place: self.desk.place.clone(),
            connected: state.connected > 0,
            connections: state.connected,
            running: state.busy,
            waiting: state.waiting.len(),
            statements: state.statements,
            slowest_ms: u64::try_from(state.slowest.as_millis()).unwrap_or(u64::MAX),
            last_error: state.last_error.clone(),
        }
    }

    /// The last statements, when the server stops: waits until those given are done, `within`
    /// at most; false when some are left.
    pub(crate) fn finish(&self, within: Duration) -> bool {
        let until = Instant::now() + within;
        let mut state = self.desk.state();
        state.stopping = true;
        self.desk.changed.notify_all();
        while state.threads > 0 {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            let waited = self.desk.changed.wait_timeout(state, left);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        true
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        self.desk.state().stopping = true;
        self.desk.changed.notify_all();
    }
}

/// A connection to the database `options` describe.
pub(crate) fn connect(options: &Options) -> Result<Box<dyn Link>, NoLink> {
    Ok(match options.kind {
        Kind::Sqlite => Box::new(super::sqlite::Sqlite::open(&options.file)?),
        Kind::Mysql => Box::new(super::Mysql::connect(options)?),
        Kind::Postgres => Box::new(super::Postgres::connect(options)?),
    })
}

/// Whether `job` may be run at all; else why not.
fn allowed(kind: Kind, job: &Job) -> Result<(), String> {
    let statements = match job {
        Job::One(_, statement) => std::slice::from_ref(statement),
        Job::Together(statements) => statements,
        Job::Columns(_) | Job::Create(_) => &[],
    };
    for statement in statements {
        if let Some(why) = text::refused(kind, &statement.sql) {
            return Err(why);
        }
        let long = |value: &Value| matches!(value, Value::Text(text) if text.len() > MAX_LENGTH);
        if statement.values.iter().any(long) {
            return Err(format!("a value is longer than {MAX_LENGTH} bytes"));
        }
    }
    Ok(())
}

/// A connection's thread.
struct Thread {
    desk: Arc<Desk>,
}

impl Drop for Thread {
    /// Counted out however it ended, so nobody waits for it.
    fn drop(&mut self) {
        self.desk.state().threads -= 1;
        self.desk.changed.notify_all();
    }
}

impl Thread {
    fn work(&self, connect: &Connect) {
        let mut link: Option<Box<dyn Link>> = None;
        let mut used = Instant::now();
        while let Some(asked) = self.next() {
            if used.elapsed() >= IDLE && link.as_mut().is_some_and(|link| !link.answers()) {
                link = None;
                self.desk.state().connected -= 1;
            }
            if link.is_none() {
                match self.connected(connect) {
                    Ok(made) => link = Some(made),
                    Err(why) => {
                        self.desk.state().busy -= 1;
                        self.done(asked, Err(why));
                        continue;
                    }
                }
            }
            let Some(open) = link.as_mut() else { continue };
            let began = Instant::now();
            // A thread that ended on a mistake of ours would leave its jobs waiting forever.
            let run = AssertUnwindSafe(|| open.run(&asked.job, self.desk.limit));
            let answer = std::panic::catch_unwind(run)
                .unwrap_or_else(|_| Err(Fault::Lost("the server failed on the answer".to_owned())));
            used = Instant::now();
            let broken = answer.as_ref().is_err_and(|fault| !fault.is_harmless());
            {
                let mut state = self.desk.state();
                state.busy -= 1;
                state.statements += 1;
                state.slowest = state.slowest.max(began.elapsed());
                if broken {
                    state.connected -= 1;
                }
                if let Err(fault) = &answer {
                    state.last_error = Some(fault.message().to_owned());
                }
            }
            if broken {
                link = None;
            }
            self.done(asked, answer);
        }
        if link.is_some() {
            self.desk.state().connected -= 1;
        }
    }

    /// The next job, waited for; none when the server stops and nothing is left.
    fn next(&self) -> Option<Asked> {
        let mut state = self.desk.state();
        loop {
            if let Some(asked) = state.waiting.pop_front() {
                state.busy += 1;
                return Some(asked);
            }
            if state.stopping {
                return None;
            }
            state = self.desk.wait(state);
        }
    }

    fn done(&self, asked: Asked, answer: Answer) {
        asked.answer(answer);
        if let Some(wake) = self.desk.wake.get() {
            wake();
        }
    }

    /// A new connection, unless one failed a moment ago.
    fn connected(&self, connect: &Connect) -> Result<Box<dyn Link>, Fault> {
        let unreachable =
            |link: &NoLink| Fault::Lost(format!("the database cannot be used: {}", link.why));
        if let Some((link, again)) = &self.desk.state().down
            && Instant::now() < *again
        {
            return Err(unreachable(link));
        }
        match connect() {
            Ok(link) => {
                let mut state = self.desk.state();
                state.connected += 1;
                let back = state.down.take().is_some();
                drop(state);
                if back {
                    info!("server", "the database answers again");
                }
                Ok(link)
            }
            Err(link) => {
                let fault = unreachable(&link);
                let mut state = self.desk.state();
                state.last_error = Some(link.why.clone());
                let first = state.down.is_none();
                state.down = Some((link, Instant::now() + AGAIN));
                drop(state);
                if first {
                    warn!(
                        "server",
                        "{} ({}); it is tried again when a resource needs it",
                        fault.message(),
                        self.desk.place
                    );
                }
                Err(fault)
            }
        }
    }
}

#[cfg(test)]
mod tests;
