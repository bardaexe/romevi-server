// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The anti-cheat's process: found beside the server, started, talked to over its standard input
//! and output (`romevi_guard_api::host`), and started again when it ends. The server goes on
//! without it meanwhile.
//!
//! On Windows it is a library, which this same program runs as `romevi-server guard-host`; on
//! other systems, where the server is one static program and can load none, a program of its own
//! that speaks the same messages.
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use romevi_guard_api::host::{FromHost, ToHost};
use romevi_guard_api::{INTERFACE_VERSION, Reply};

use super::{Guard, feed::Feed};

/// The anti-cheat's file beside the server.
pub(crate) const FILE: &str = if cfg!(windows) {
    "romevi_guard_server.dll"
} else {
    "romevi-guard-server"
};
/// How long after its first end the process is started again; twice as long after each next one.
const FIRST_WAIT: Duration = Duration::from_secs(1);
/// The longest wait. A process that ran as long as this starts from [`FIRST_WAIT`] again.
const LONGEST_WAIT: Duration = Duration::from_secs(5 * 60);

/// What runs the anti-cheat: a program and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Program {
    path: PathBuf,
    arguments: Vec<PathBuf>,
}

impl Program {
    /// The anti-cheat beside `server` (this program), if it is there.
    pub(crate) fn beside(server: &Path) -> Option<Self> {
        let file = server.parent()?.join(FILE);
        file.is_file().then(|| match cfg!(windows) {
            true => Self {
                path: server.to_owned(),
                arguments: vec!["guard-host".into(), file],
            },
            false => Self {
                path: file,
                arguments: Vec::new(),
            },
        })
    }

    /// Starts it.
    pub(crate) fn launch(&self) -> io::Result<Link> {
        let mut command = Command::new(&self.path);
        command
            .args(&self.arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            /// `CREATE_NO_WINDOW`: no console of its own, and none of the server's Ctrl+C.
            const NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let missing = || io::Error::other("no pipe to it");
        let to = child.stdin.take().ok_or_else(missing)?;
        let from = child.stdout.take().ok_or_else(missing)?;
        Ok(Link {
            from: Box::new(from),
            to: Box::new(to),
            end: Box::new(move || {
                // Gone already, or it does not listen any more.
                let _ = child.kill();
                let _ = child.wait();
            }),
        })
    }
}

/// A started process: what it says, what it is told, and how it is ended for good.
pub(crate) struct Link {
    pub(crate) from: Box<dyn Read + Send>,
    pub(crate) to: Box<dyn Write + Send>,
    pub(crate) end: Box<dyn FnOnce() + Send>,
}

/// How a process ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum End {
    /// It cannot run here, and starting it again changes nothing.
    Refused(String),
    /// It stopped, for this reason.
    Stopped(String),
}

/// What is heard of a process while it runs.
pub(crate) enum Heard {
    /// It takes the feed from now on.
    Ready,
    Reply(Reply),
}

/// Talks to a started process until it ends: it is given `config`, then the feed.
pub(crate) fn talk(link: Link, config: &[u8], feed: &Feed, heard: &dyn Fn(Heard)) -> End {
    let Link {
        mut from,
        mut to,
        end,
    } = link;
    let start = ToHost::Start {
        version: INTERFACE_VERSION,
        config: config.to_vec(),
    };
    let greeted = start
        .send(&mut to)
        .and_then(|()| to.flush())
        .and_then(|()| FromHost::receive(&mut from));
    let refused = match greeted {
        Ok(Some(FromHost::Ready)) => None,
        Ok(Some(FromHost::Refused(why))) => Some(End::Refused(why)),
        Ok(_) => Some(End::Stopped("it ended before it was ready".into())),
        Err(error) => Some(End::Stopped(error.to_string())),
    };
    if let Some(refused) = refused {
        end();
        return refused;
    }
    feed.open();
    heard(Heard::Ready);
    let why = std::thread::scope(|scope| {
        scope.spawn(move || {
            // Its input ends with `to`, which ends the process.
            let mut to = BufWriter::new(to);
            while let Some(records) = feed.next() {
                let sent = records
                    .into_iter()
                    .try_for_each(|record| ToHost::Observation(record).send(&mut to))
                    .and_then(|()| to.flush());
                if sent.is_err() {
                    return;
                }
            }
        });
        let why = loop {
            match FromHost::receive(&mut from) {
                Ok(Some(FromHost::Reply(reply))) => heard(Heard::Reply(reply)),
                Ok(Some(_)) => break "it answered out of turn".to_owned(),
                Ok(None) => break "its process ended".to_owned(),
                Err(error) => break error.to_string(),
            }
        };
        feed.close();
        // Before the writer is waited for: it may wait for a process that reads no more.
        end();
        why
    });
    End::Stopped(why)
}

/// How long to wait before each start.
#[derive(Default)]
pub(crate) struct Backoff {
    last: Option<Duration>,
}

impl Backoff {
    /// The wait after a process that ran for `ran` ended.
    pub(crate) fn after(&mut self, ran: Duration) -> Duration {
        let wait = match self.last {
            Some(last) if ran < LONGEST_WAIT => (last * 2).min(LONGEST_WAIT),
            _ => FIRST_WAIT,
        };
        self.last = Some(wait);
        wait
    }
}

/// How the anti-cheat stands, for `status`, the console and `AntiCheat.IsDetecting`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum State {
    /// There is none beside the server.
    #[default]
    Absent,
    /// It is being started, or waits for its next start.
    Starting,
    Running,
    /// It cannot run here, for this reason.
    Refused(String),
}

/// Keeps the process running until the server stops or the process refuses. `wait` is how the
/// time between two starts passes.
pub(crate) fn keep(
    guard: &Guard,
    launch: &dyn Fn() -> io::Result<Link>,
    heard: &dyn Fn(Heard),
    wait: &dyn Fn(Duration),
) {
    let mut backoff = Backoff::default();
    while !guard.stopping() {
        guard.set_state(State::Starting);
        let began = Instant::now();
        let heard = |what: Heard| {
            if matches!(what, Heard::Ready) {
                guard.set_state(State::Running);
            }
            heard(what);
            // The server closed while it was being started.
            if guard.stopping() {
                guard.feed.close();
            }
        };
        let end = match launch() {
            // The configuration comes from ROME VI later: none for now.
            Ok(link) => talk(link, &[], &guard.feed, &heard),
            Err(error) => End::Stopped(error.to_string()),
        };
        match end {
            End::Refused(why) => {
                warn!(
                    "guard",
                    "the anti-cheat cannot run here: {why}. {}",
                    super::NOTICE
                );
                guard.set_state(State::Refused(why));
                return;
            }
            End::Stopped(_) if guard.stopping() => return,
            End::Stopped(why) => {
                let next = backoff.after(began.elapsed());
                guard.set_state(State::Starting);
                warn!(
                    "guard",
                    "the anti-cheat stopped ({why}); the server goes on with its own rules and starts it again in {} s",
                    next.as_secs()
                );
                wait(next);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_guard_api::library::{FAILED, Functions, OK};
    use romevi_guard_api::{Library, Observation, stub};
    use std::cell::{Cell, RefCell};

    /// The kind of an observation the test library fails on.
    const FATAL: u16 = 666;

    unsafe extern "C" fn feed(record: *const u8, length: usize) -> i32 {
        // SAFETY: the caller gives one slice's pointer and length.
        let bytes = unsafe { std::slice::from_raw_parts(record, length) };
        match Observation::decode(bytes) {
            Ok(observation) if observation.kind == FATAL => FAILED,
            _ => OK,
        }
    }

    /// A process in this one: a thread that serves a library over two pipes.
    fn link(load: fn(&[u8]) -> Result<Library, String>) -> Link {
        let (its_input, to) = io::pipe().unwrap();
        let (from, its_output) = io::pipe().unwrap();
        let process = std::thread::spawn(move || {
            let _ = romevi_guard_api::host::serve(load, its_input, its_output);
        });
        Link {
            from: Box::new(from),
            to: Box::new(to),
            end: Box::new(move || drop(process)),
        }
    }

    fn fragile(_: &[u8]) -> Result<Library, String> {
        let functions = Functions {
            feed,
            ..stub::FUNCTIONS
        };
        // SAFETY: the stub's functions and the one above keep to what `Functions` says.
        unsafe { Library::start(functions, b"") }.map_err(|error| error.to_string())
    }

    fn record(kind: u16) -> Observation {
        Observation {
            kind,
            at: 0,
            player: 0,
            body: Vec::new(),
        }
    }

    #[test]
    fn a_library_that_fails_is_started_again_and_the_server_goes_on() {
        let guard = Guard::default();
        let (ready, waits) = (Cell::new(0), RefCell::new(Vec::new()));
        let heard = |what: Heard| {
            if matches!(what, Heard::Ready) {
                ready.set(ready.get() + 1);
                assert_eq!(guard.state(), State::Running);
                guard.feed.put(record(1));
                guard.feed.put(record(FATAL));
            }
        };
        let wait = |next: Duration| {
            assert!(!guard.feed.is_open(), "nothing is kept while it is down");
            waits.borrow_mut().push(next.as_secs());
            if waits.borrow().len() == 3 {
                guard.stop();
            }
        };
        keep(&guard, &|| Ok(link(fragile)), &heard, &wait);
        assert_eq!(ready.get(), 3);
        assert_eq!(*waits.borrow(), [1, 2, 4]);
    }

    #[test]
    fn one_that_refuses_is_not_started_again() {
        let guard = Guard::default();
        let starts = Cell::new(0);
        let launch = || {
            starts.set(starts.get() + 1);
            Ok(link(|_| Err("another version".into())))
        };
        keep(&guard, &launch, &|_| unreachable!(), &|_| unreachable!());
        assert_eq!(starts.get(), 1);
        assert_eq!(guard.state(), State::Refused("another version".into()));
    }

    #[test]
    fn the_waits_double_up_to_the_longest_and_a_long_run_starts_them_over() {
        let mut backoff = Backoff::default();
        let short = Duration::ZERO;
        let waits: Vec<u64> = (0..11).map(|_| backoff.after(short).as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300]);
        assert_eq!(backoff.after(LONGEST_WAIT), FIRST_WAIT);
    }

    #[test]
    fn a_folder_without_the_file_has_no_anti_cheat() {
        assert_eq!(Program::beside(Path::new("nowhere/romevi-server")), None);
    }
}
