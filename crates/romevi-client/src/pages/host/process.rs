// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The host's process: started locked down, run with the pages and the words for them, and what it
//! says.

use std::{
    collections::{BTreeMap, VecDeque},
    io::{BufReader, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use romevi_nui::{
    ipc::{self, FromHost, ToHost},
    launch,
    shm::Shared,
};
use romevi_session::{packet::ToServer, resource::ui_cache::Page};

use super::builtin::Builtin;
use super::input::Polled;
use super::watchdog::{
    Arrivals, Ended, Failure, Health, Heard, QUIT, SLOW, SLOW_EVERY, judge, restart_for_network,
    seconds, supervise,
};
use super::{HOST, HOST_FOLDER};

/// What the supervisor ([`supervise`]) does with the host.
pub(super) enum Out {
    Say(ToHost),
    /// That resource's page was added or changed (it is in `Nui::pages` already): shown by the
    /// host running, or, when it lists sites and that host was started without the network,
    /// by the next one, started once the pages stop arriving ([`Arrivals`]).
    Page(String),
    /// A file host `run` asked for, read here. One for an earlier host is dropped.
    File {
        run: u64,
        id: u64,
        bytes: Option<Vec<u8>>,
    },
    /// That resource's page stopped answering in host `run`: end it, start one without it.
    Hung {
        run: u64,
        resource: String,
    },
}

/// A page shown: what it is, where its files are, and whether it is left out.
pub(super) struct Shown {
    pub(super) page: Page,
    /// Its server, as the host names it.
    pub(super) server: String,
    /// It stopped answering: left out until its resource sends it again.
    pub(super) held: bool,
}

impl Shown {
    pub(super) fn message(&self) -> ToHost {
        ToHost::Page {
            resource: self.page.resource.clone(),
            version: self.page.version.clone(),
            server: self.server.clone(),
            index: serde_json::to_value(&self.page.index).unwrap_or_default(),
        }
    }
}

pub(super) struct Nui {
    pub(super) picture: Shared,
    to_host: Mutex<mpsc::Sender<Out>>,
    pub(super) callbacks: Mutex<mpsc::Receiver<ToServer>>,
    /// Which resources' pages have the focus, and whether with the mouse.
    pub(super) focus: Mutex<BTreeMap<String, bool>>,
    pub(super) keys: AtomicBool,
    pub(super) cursor: AtomicBool,
    pub(super) polled: Mutex<Polled>,
    /// Pages shown, by resource.
    pub(super) pages: Mutex<BTreeMap<String, Shown>>,
    /// The framework's own pages shown, by name.
    pub(super) builtins: Mutex<BTreeMap<&'static str, &'static Builtin>>,
    /// Resources whose page the player took the focus back from, for the server.
    pub(super) released: Mutex<Vec<String>>,
}

// SAFETY: the shared picture is plain memory behind atomics; everything else is behind locks.
unsafe impl Sync for Nui {}

static NUI: OnceLock<Option<Nui>> = OnceLock::new();

pub(super) fn nui() -> Option<&'static Nui> {
    NUI.get()?.as_ref()
}

/// Start the host, once. `false` when pages cannot be shown in this game (said in the log).
pub fn start() -> bool {
    NUI.get_or_init(|| match launch() {
        Ok(nui) => {
            follow_sound();
            Some(nui)
        }
        Err(reason) => {
            tracing::warn!("pages (NUI) are off: {reason}");
            None
        }
    })
    .is_some()
}

/// Every 200 ms, the level the pages' sound should have, to the host when it changed (and
/// every few seconds anyway, for a host that missed it).
fn follow_sound() {
    let spawned = std::thread::Builder::new()
        .name("romevi-nui-sound".into())
        .spawn(|| {
            #[cfg(windows)]
            let _com = romevi_nui::audio::Com::new();
            let mut follow = romevi_nui::audio::Follow::default();
            let mut told: Option<romevi_nui::audio::Level> = None;
            let mut since_told = 0u32;
            loop {
                std::thread::sleep(Duration::from_millis(200));
                #[cfg(windows)]
                let (session, in_front) =
                    (romevi_nui::audio::game(), romevi_nui::audio::in_front());
                #[cfg(not(windows))]
                let (session, in_front) = (None, true);
                let level = follow.level(session, in_front, std::time::Instant::now());
                since_told += 1;
                let changed = told.is_none_or(|told| {
                    told.muted != level.muted || (told.volume - level.volume).abs() > 0.01
                });
                if changed || since_told >= 25 {
                    let Some(nui) = nui() else { return };
                    nui.send(ToHost::Audio {
                        volume: level.volume,
                        muted: level.muted,
                    });
                    told = Some(level);
                    since_told = 0;
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!("pages (NUI): their sound will not follow the game's: {error}");
    }
}

fn host_path() -> Option<PathBuf> {
    if let Some(path) = crate::platform::settings::nui_host() {
        return Some(path);
    }
    let dll = crate::platform::settings::client_dll()?;
    let framework = dll.parent()?;
    let path = framework.join(HOST_FOLDER).join(HOST);
    Some(if path.is_file() {
        path
    } else {
        framework.join(HOST)
    })
}

fn launch() -> Result<Nui, String> {
    let path = host_path().ok_or("where the framework is installed is not known")?;
    if !path.is_file() {
        return Err(format!("{} is not installed", path.display()));
    }
    let picture = Shared::create().map_err(|error| format!("no shared picture: {error}"))?;
    let (to_host, outbox) = mpsc::channel::<Out>();
    let (called, callbacks) = mpsc::channel::<ToServer>();
    std::thread::Builder::new()
        .name("romevi-nui".into())
        .spawn(move || supervise(&path, &outbox, &called))
        .map_err(|error| error.to_string())?;
    Ok(Nui {
        picture,
        to_host: Mutex::new(to_host),
        callbacks: Mutex::new(callbacks),
        focus: Mutex::default(),
        keys: AtomicBool::new(false),
        cursor: AtomicBool::new(false),
        polled: Mutex::default(),
        pages: Mutex::default(),
        builtins: Mutex::default(),
        released: Mutex::default(),
    })
}

impl Nui {
    /// Whether a page shown lists sites: the host needs the network.
    fn wants_network(&self) -> bool {
        self.pages.lock().is_ok_and(|pages| {
            pages
                .values()
                .any(|shown| !shown.held && !shown.page.index.sites.is_empty())
        })
    }

    /// One run of the host (number `run`): start it, show the pages, carry the words both ways
    /// (those in `backlog` first), watch it. The host has ended when this returns.
    pub(super) fn run(
        &self,
        program: &std::path::Path,
        outbox: &mpsc::Receiver<Out>,
        backlog: &mut VecDeque<Out>,
        called: &mpsc::Sender<ToServer>,
        run: u64,
        strict: bool,
    ) -> Ended {
        let network = self.wants_network();
        let size = self
            .polled
            .lock()
            .map(|polled| polled.size)
            .unwrap_or_default();
        let options = launch::Options {
            network,
            width: if size.0 == 0 { 1920 } else { size.0 },
            height: if size.1 == 0 { 1080 } else { size.1 },
            limits: launch::Limits::default(),
            strict_handles: strict,
            priority: launch::Priority::AboveNormal,
        };
        let host = match launch::start(program, &self.picture, &options) {
            Ok(host) => host,
            // Not a host that failed: one that cannot start. Nothing to retry.
            Err(reason) => return Ended::Off(reason),
        };
        let priority = match &host.priority {
            Ok(priority) => priority.name(),
            Err(error) => {
                tracing::warn!(
                    "pages (NUI): the host's priority could not be raised ({error}): it runs at \
                     normal priority, and its pages may lag or stop while the game is busy"
                );
                "normal (not raised)"
            }
        };
        match host.isolation {
            launch::Isolation::Container => tracing::info!(
                "pages (NUI): {} started in its sandbox{}, strict handle checks {}, priority {priority}",
                program.display(),
                if network {
                    ", with the sites pages list"
                } else {
                    ", without network"
                },
                if options.strict_handles {
                    "on"
                } else {
                    "off (the player turned them off)"
                }
            ),
            launch::Isolation::Wine => tracing::warn!(
                "pages (NUI): {} started without Windows's sandbox (Wine or Proton enforces none \
                 of it): only the engine's own limits hold; priority {priority}",
                program.display()
            ),
        }
        let started = Instant::now();
        // What it says (`listen`), for `judge`.
        let heard = Arc::new(Mutex::new(Heard::default()));
        let reader = match host.from_host.try_clone() {
            Ok(reader) => reader,
            Err(error) => {
                return Ended::Failed(Failure::Other(format!("the host's pipe: {error}")));
            }
        };
        let (hearing, called) = (Arc::clone(&heard), called.clone());
        let listening = std::thread::Builder::new()
            .name("romevi-nui-in".into())
            .spawn(move || listen(reader, &hearing, started, &called, run));
        if let Err(error) = listening {
            return Ended::Failed(Failure::Other(format!("the host's pipe: {error}")));
        }
        let up = || heard.lock().is_ok_and(|heard| heard.up.is_some());
        // Its pipe broke: it ended (with its code, if it has by now), or it stopped reading.
        let stopped = || match host.wait(Duration::from_millis(500)) {
            Some(code) => Ended::Failed(Failure::exited(code, up(), started.elapsed())),
            None => Ended::Failed(Failure::Other(
                "the host stopped reading the game's words".into(),
            )),
        };
        let mut output = std::io::BufWriter::new(&host.to_host);
        let mut shown: Vec<ToHost> = self
            .pages
            .lock()
            .map(|pages| {
                pages
                    .values()
                    .filter(|shown| !shown.held)
                    .map(Shown::message)
                    .collect()
            })
            .unwrap_or_default();
        if let Ok(builtins) = self.builtins.lock() {
            shown.extend(builtins.values().map(|page| page.message()));
        }
        for message in shown {
            if ipc::write(&mut output, &message).is_err() {
                return stopped();
            }
        }
        // Pages that list sites, come while this host has no network.
        let mut arrivals = Arrivals::default();
        // Whether its first turn was told, and since when its loop is slow (and the longest it
        // went without a turn meanwhile, and when that was last told).
        let mut told_up = false;
        let mut slow: Option<(Duration, Instant)> = None;
        loop {
            let next = match backlog.pop_front() {
                Some(out) => Ok(out),
                // Sooner while a start for the network waits.
                None => outbox.recv_timeout(Duration::from_millis(if arrivals.waiting() {
                    50
                } else {
                    250
                })),
            };
            match next {
                Ok(Out::Say(message)) => {
                    if ipc::write(&mut output, &message).is_err() {
                        return stopped();
                    }
                }
                Ok(Out::Page(resource)) => {
                    let page = self.pages.lock().ok().and_then(|pages| {
                        pages
                            .get(&resource)
                            .filter(|shown| !shown.held)
                            .map(|shown| (shown.message(), !shown.page.index.sites.is_empty()))
                    });
                    match page {
                        // It needs the network this host was started without: the next host
                        // shows it, started once the pages stop arriving.
                        Some((_, true)) if !network => arrivals.arrived(Instant::now()),
                        Some((message, _)) if ipc::write(&mut output, &message).is_err() => {
                            return stopped();
                        }
                        Some(_) => {}
                        // Unloaded since, or left out.
                        None => {}
                    }
                }
                Ok(Out::File {
                    run: asked,
                    id,
                    bytes,
                }) if asked == run => {
                    let size = bytes.as_ref().map(|bytes| bytes.len() as u64);
                    let written =
                        ipc::write(&mut output, &ToHost::File { id, size }).and_then(|()| {
                            bytes.map_or(Ok(()), |bytes| ipc::write_bytes(&mut output, &bytes))
                        });
                    if written.is_err() {
                        return stopped();
                    }
                }
                Ok(Out::Hung {
                    run: hung,
                    resource,
                }) if hung == run => {
                    let held = self.pages.lock().is_ok_and(|mut pages| {
                        pages
                            .get_mut(&resource)
                            .is_some_and(|shown| !std::mem::replace(&mut shown.held, true))
                    });
                    if held {
                        return Ended::Failed(Failure::Other(format!(
                            "the page of {resource} stopped answering (its script does not \
                             return); it is left out until its resource sends it again"
                        )));
                    }
                }
                // An earlier host's: its file or its hung page are nothing to this one.
                Ok(Out::File { .. } | Out::Hung { .. }) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ended::Closed,
            }
            let _ = output.flush();
            if let Some(code) = host.ended() {
                return Ended::Failed(Failure::exited(code, up(), started.elapsed()));
            }
            let now = heard.lock().map(|heard| heard.clone()).unwrap_or_default();
            match judge(&now, started.elapsed()) {
                Health::Starting => {}
                Health::Stopped(reason) => {
                    host.kill();
                    return Ended::Failed(Failure::Other(reason));
                }
                Health::Running { age } => {
                    if !told_up && let Some(up) = now.up {
                        told_up = true;
                        tracing::info!(
                            "pages (NUI): the host is up: its main loop turned {} s after its start",
                            seconds(up)
                        );
                    }
                    if age > SLOW {
                        let longest = slow.map_or(age, |(longest, _)| longest.max(age));
                        let due = slow.is_none_or(|(_, told)| told.elapsed() >= SLOW_EVERY);
                        let told = if due {
                            tracing::warn!(
                                "pages (NUI): the host's main loop has not turned for {} s (step \
                                 {}); it still speaks, so it waits for processor time or is stuck \
                                 in that step",
                                seconds(age),
                                now.step()
                            );
                            Instant::now()
                        } else {
                            slow.map_or_else(Instant::now, |(_, told)| told)
                        };
                        slow = Some((longest, told));
                    } else if let Some((longest, _)) = slow.take() {
                        tracing::info!(
                            "pages (NUI): the host's main loop turns again (it went up to {} s \
                             without a turn)",
                            seconds(longest)
                        );
                    }
                }
            }
            if arrivals.waiting() {
                if !self.wants_network() {
                    // The pages that wanted it went.
                    arrivals = Arrivals::default();
                } else if restart_for_network(
                    true,
                    network,
                    &arrivals,
                    now.up.is_some(),
                    started.elapsed(),
                    Instant::now(),
                ) {
                    // Asked to quit; ended if it does not (when `host` goes).
                    if ipc::write(&mut output, &ToHost::Quit).is_ok() && output.flush().is_ok() {
                        host.wait(QUIT);
                    }
                    return Ended::Restart;
                }
            }
        }
    }
}

/// The words of host `run`, as they come: callbacks for the server, files to read, the log,
/// and whether it runs.
fn listen(
    reader: std::fs::File,
    heard: &Mutex<Heard>,
    started: Instant,
    called: &mpsc::Sender<ToServer>,
    run: u64,
) {
    let mut input = BufReader::new(reader);
    loop {
        let message = match ipc::read::<FromHost>(&mut input) {
            Ok(Some(message)) => message,
            // The host closed its end: it ended.
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(
                    "pages (NUI): a line from the host cannot be read ({error}); it is not \
                     listened to any more, and is ended"
                );
                if let Ok(mut heard) = heard.lock() {
                    heard.broken = Some(error.to_string());
                }
                return;
            }
        };
        let Some(nui) = nui() else { return };
        match message {
            FromHost::Alive { turned_ms, phase } => {
                if let Ok(mut heard) = heard.lock() {
                    heard.alive(started.elapsed(), turned_ms, phase);
                }
            }
            FromHost::Callback {
                resource,
                name,
                id,
                body,
            } => {
                let callback = ToServer::NuiCallback {
                    resource,
                    name,
                    id,
                    body,
                };
                if called.send(callback).is_err() {
                    return;
                }
            }
            FromHost::Read { id, resource, path } => {
                // Only a file of a page shown, as its index lists it, checked against its hash;
                // the framework's own pages' from this DLL.
                let builtin = nui
                    .builtins
                    .lock()
                    .ok()
                    .and_then(|builtins| builtins.get(resource.as_str()).copied());
                let bytes = match builtin {
                    Some(page) => page.read(&path),
                    None => nui
                        .pages
                        .lock()
                        .ok()
                        .and_then(|pages| {
                            pages
                                .get(&resource)
                                .filter(|shown| !shown.held)
                                .map(|shown| shown.page.clone())
                        })
                        .and_then(|page| page.read(&path)),
                };
                nui.out(Out::File { run, id, bytes });
            }
            FromHost::Hung { resource } => nui.out(Out::Hung { run, resource }),
            FromHost::Log { text } => tracing::info!("page: {text}"),
        }
    }
}

impl Nui {
    pub(super) fn out(&self, out: Out) {
        if let Ok(to_host) = self.to_host.lock() {
            let _ = to_host.send(out);
        }
    }

    pub(super) fn send(&self, message: ToHost) {
        self.out(Out::Say(message));
    }

    pub(super) fn refocus(&self) {
        let (keys, cursor) = self
            .focus
            .lock()
            .map(|focus| (!focus.is_empty(), focus.values().any(|cursor| *cursor)))
            .unwrap_or_default();
        self.keys.store(keys, Ordering::Release);
        self.cursor.store(cursor, Ordering::Release);
    }
}
