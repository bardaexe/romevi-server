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
        atomic::{AtomicBool, AtomicU64},
        mpsc,
    },
    time::{Duration, Instant},
};

use romevi_link::nui_cache::Page;
use romevi_nui::{
    ipc::{self, FromHost, PHONE_VIEW, ToHost},
    launch,
    shm::Shared,
};
use romevi_session::packet::ToServer;

use super::builtin::Builtin;
use super::focus::Focus;
use super::input::Polled;
use super::talk::Waiting;
use super::turn::{Carried, WAIT_FOR_WORDS, WAIT_WHILE_ARRIVING, Watch};
use super::watchdog::{Ended, Failure, Heard, supervise};
use super::{HOST, HOST_FOLDER};
use crate::pages::phone_apps;

/// What the supervisor ([`supervise`]) does with the host.
pub(super) enum Out {
    Say(ToHost),
    /// That resource's page was added or changed (it is in `Nui::pages` already): shown by the
    /// host running, or, when it lists sites and that host was started without the network,
    /// by the next one, started once the pages stop arriving ([`super::watchdog::Arrivals`]).
    Page(String),
    /// The game is recorded with sound, or not any more ([`super::sound`]).
    Sound,
    /// A file host `run` asked for, read here. One for an earlier host is dropped.
    File {
        run: u64,
        id: u64,
        bytes: Option<Vec<u8>>,
    },
    /// That resource's page (or its DUI `view`'s) stopped answering in host `run`: end it,
    /// start one without it.
    Hung {
        run: u64,
        resource: String,
        view: Option<u32>,
    },
    /// DUI `view` was made ([`crate::pages::dui`]): its memory handed to the host, which loads
    /// its page.
    View(u32),
    /// Whether anybody sees DUI `view` changed: the host is told what is so when this is carried
    /// ([`crate::pages::dui::watched`]), so a word that waited is never an old one.
    Seen(u32),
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
    /// The sites its page may reach: those of its list the player allowed for this server
    /// (`crate::pages::permissions`).
    pub(super) fn sites(&self) -> Vec<String> {
        crate::pages::permissions::sites(&self.page.index.sites)
    }

    /// What the host is told of it: its index with only the sites it may reach. Its version
    /// names those sites too, so the host loads it again when they change.
    pub(super) fn message(&self) -> ToHost {
        let mut index = self.page.index.clone();
        index.sites = self.sites();
        let version = if index.sites.is_empty() {
            self.page.version.clone()
        } else {
            let sites = romevi_session::resource::hash(index.sites.join("\n").as_bytes());
            format!("{}-{sites}", self.page.version)
        };
        ToHost::Page {
            resource: self.page.resource.clone(),
            version,
            server: self.server.clone(),
            index: serde_json::to_value(&index).unwrap_or_default(),
        }
    }
}

pub(super) struct Nui {
    pub(super) picture: Shared,
    to_host: Mutex<mpsc::Sender<Out>>,
    pub(super) callbacks: Mutex<mpsc::Receiver<ToServer>>,
    /// How many of them wait, so the session sends them at once instead of at its next turn.
    pub(super) waiting: Waiting,
    /// Which pages have the keyboard and the mouse.
    pub(super) focus: Focus,
    /// The host runs and its loop turns: what the pages are given reaches them. While it does not
    /// (starting, hung, gone), no page holds the keyboard or the mouse.
    pub(super) answers: AtomicBool,
    /// The host running said it understands [`ToHost::ViewSeen`] (an older one ends on it).
    pub(super) views_seen: AtomicBool,
    /// Key presses sent to the pages since one was last given the keyboard: how many, for the log.
    pub(super) pressed: AtomicU64,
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

/// Whether pages may be shown in this game: the drawing layer is on, and this game may start the
/// host.
pub(crate) fn possible() -> bool {
    crate::platform::settings::drawing_layer() && crate::platform::host::may_start_programs()
}

/// Start the host, once. `false` when pages cannot be shown in this game (said in the log), and
/// always with the drawing layer off (a safe start: the host is never started, said at attach).
pub fn start() -> bool {
    if !possible() {
        return false;
    }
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

/// How often the pages' sound level is looked at.
const SOUND_EVERY: Duration = Duration::from_millis(200);
/// A volume change smaller than this is not told.
const VOLUME_STEP: f32 = 0.01;
/// The level is told after this many looks anyway (five seconds), for a host that missed it.
const TELL_ANYWAY: u32 = 25;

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
                std::thread::sleep(SOUND_EVERY);
                #[cfg(windows)]
                let (session, in_front) =
                    (romevi_nui::audio::game(), romevi_nui::audio::in_front());
                #[cfg(not(windows))]
                let (session, in_front) = (None, true);
                let level = follow.level(session, in_front, std::time::Instant::now());
                since_told += 1;
                let changed = told.is_none_or(|told| {
                    told.muted != level.muted || (told.volume - level.volume).abs() > VOLUME_STEP
                });
                if changed || since_told >= TELL_ANYWAY {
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
    Ok(Nui::new(picture, to_host, callbacks))
}

impl Nui {
    pub(super) fn new(
        picture: Shared,
        to_host: mpsc::Sender<Out>,
        callbacks: mpsc::Receiver<ToServer>,
    ) -> Self {
        Self {
            picture,
            to_host: Mutex::new(to_host),
            callbacks: Mutex::new(callbacks),
            waiting: Waiting::default(),
            focus: Focus::default(),
            answers: AtomicBool::new(false),
            views_seen: AtomicBool::new(false),
            pressed: AtomicU64::new(0),
            polled: Mutex::default(),
            pages: Mutex::default(),
            builtins: Mutex::default(),
            released: Mutex::default(),
        }
    }

    /// Whether a page shown lists sites: the host needs the network.
    pub(super) fn wants_network(&self) -> bool {
        self.pages.lock().is_ok_and(|pages| {
            pages
                .values()
                .any(|shown| !shown.held && !shown.sites().is_empty())
        }) || self.builtins_want_network()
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
        let options = self.options(network, strict);
        let host = match launch::start(program, &self.picture, &options) {
            Ok(host) => host,
            // Not a host that failed: one that cannot start. Nothing to retry.
            Err(reason) => return Ended::Off(reason),
        };
        log_started(&host, program, &options);
        let started = Instant::now();
        let _ends = super::talk::Ends(&self.picture);
        // What it says (`listen`), for `judge`.
        let heard = Arc::new(Mutex::new(Heard::default()));
        if let Err(ended) = hear(&host, &heard, started, called, run) {
            return ended;
        }
        let up = || heard.lock().is_ok_and(|heard| heard.up.is_some());
        // Its pipe broke: it ended (with its code, if it has by now), or it stopped reading.
        let stopped = || match host.wait(PIPE_BROKEN_WAIT) {
            Some(code) => Ended::Failed(Failure::exited(code, up(), started.elapsed())),
            None => Ended::Failed(Failure::Other(
                "the host stopped reading the game's words".into(),
            )),
        };
        let mut output = std::io::BufWriter::new(&host.to_host);
        if self.show_pages(&host, &mut output).is_err() {
            return stopped();
        }
        let mut watch = Watch::new(network);
        loop {
            let next = match backlog.pop_front() {
                Some(out) => Ok(out),
                // Sooner while a start for the network waits.
                None => outbox.recv_timeout(if watch.arrivals.waiting() {
                    WAIT_WHILE_ARRIVING
                } else {
                    WAIT_FOR_WORDS
                }),
            };
            match self.carry(next, &host, &mut output, &mut watch, run) {
                Carried::On => {}
                Carried::Broken => return stopped(),
                Carried::Ended(ended) => return ended,
            }
            let _ = output.flush();
            if let Some(code) = host.ended() {
                return Ended::Failed(Failure::exited(code, up(), started.elapsed()));
            }
            let now = heard.lock().map(|heard| heard.clone()).unwrap_or_default();
            if let Some(ended) = watch.judged(&host, &now, started) {
                return ended;
            }
            self.heard_now(&now, started.elapsed());
            crate::pages::stats::host(host.processor_time(), options.limits.processors);
            if let Some(ended) =
                self.restart_for_pages(&host, &mut output, &mut watch, &now, started)
            {
                return ended;
            }
        }
    }

    /// How the host starts: with the network or without, at the game's size (or
    /// [`FIRST_SIZE`] before the first poll).
    fn options(&self, network: bool, strict: bool) -> launch::Options {
        let size = self
            .polled
            .lock()
            .map(|polled| polled.size)
            .unwrap_or_default();
        launch::Options {
            network,
            width: if size.0 == 0 { FIRST_SIZE.0 } else { size.0 },
            height: if size.1 == 0 { FIRST_SIZE.1 } else { size.1 },
            limits: launch::Limits::default(),
            strict_handles: strict,
            priority: launch::Priority::AboveNormal,
        }
    }

    /// The pages shown (not left out), the framework's own and the DUIs, to a host just
    /// started.
    fn show_pages(&self, host: &launch::Host, output: &mut impl Write) -> std::io::Result<()> {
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
            ipc::write(output, &message)?;
        }
        for holder in self.holders() {
            ipc::write(output, &holder)?;
        }
        for id in crate::pages::dui::live() {
            if let Some(view) = super::view::view_for(host, id) {
                ipc::write(output, &view)?;
            }
        }
        if super::sound::wanted() {
            ipc::write(output, &super::sound::sound_for(host))?;
        }
        Ok(())
    }
}

/// The size a host starts at before the game's first poll said its size.
const FIRST_SIZE: (u32, u32) = (1920, 1080);
/// How long a host whose pipe broke is given to end, for its exit code.
const PIPE_BROKEN_WAIT: Duration = Duration::from_millis(500);
/// The host started: its priority and its sandbox, in the log.
fn log_started(host: &launch::Host, program: &std::path::Path, options: &launch::Options) {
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
            if options.network {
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
}

/// What host `run` says, heard on a thread of its own ([`listen`]).
fn hear(
    host: &launch::Host,
    heard: &Arc<Mutex<Heard>>,
    started: Instant,
    called: &mpsc::Sender<ToServer>,
    run: u64,
) -> Result<(), Ended> {
    let reader = match host.from_host.try_clone() {
        Ok(reader) => reader,
        Err(error) => {
            return Err(Ended::Failed(Failure::Other(format!(
                "the host's pipe: {error}"
            ))));
        }
    };
    let (hearing, called) = (Arc::clone(heard), called.clone());
    let listening = std::thread::Builder::new()
        .name("romevi-nui-in".into())
        .spawn(move || listen(reader, &hearing, started, &called, run));
    if let Err(error) = listening {
        return Err(Ended::Failed(Failure::Other(format!(
            "the host's pipe: {error}"
        ))));
    }
    Ok(())
}

/// Raise the calling thread to above-normal priority. The threads that carry words between the
/// game and the host (this file's `romevi-nui-in`, the supervisor) run inside a game whose own
/// threads are raised: at normal priority they wait for a time slice whenever the game fills
/// the processor, and a page's click, picture or callback waits with them. They sleep on a pipe
/// or a queue the rest of the time, so they take little. A failure is logged and ignored.
pub(crate) fn raise_this_thread(name: &str) {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        };
        // SAFETY: this thread's own pseudo-handle, valid for the call.
        if let Err(error) =
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) }
        {
            tracing::warn!("pages (NUI): {name} stays at normal priority: {error}");
        }
    }
    #[cfg(not(windows))]
    let _ = name;
}

/// A page's `callback` queued for the server; false once nobody takes them any more.
fn forward(nui: &Nui, called: &mpsc::Sender<ToServer>, callback: ToServer) -> bool {
    nui.waiting.heard();
    let sent = called.send(callback).is_ok();
    if !sent {
        nui.waiting.taken(1);
    }
    sent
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
    raise_this_thread("the thread that hears the host");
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
            alive @ FromHost::Alive { .. } => {
                if let Ok(mut heard) = heard.lock() {
                    heard.said(started.elapsed(), alive);
                }
            }
            // A DUI's page calls its resource as the page over the screen does.
            FromHost::Callback {
                resource,
                name,
                id,
                body,
                view,
            } => {
                // What an app's page in the phone says to the framework itself.
                if view == Some(PHONE_VIEW) && name.starts_with(phone_apps::CALLS) {
                    phone_apps::called(&resource, &name, body);
                    super::view::taken(nui, id);
                    continue;
                }
                crate::pages::stats::heard(id);
                let callback = ToServer::NuiCallback {
                    resource,
                    name,
                    id,
                    body,
                };
                if !forward(nui, called, callback) {
                    return;
                }
            }
            FromHost::Read { id, resource, path } => {
                let bytes = read(nui, &resource, &path);
                nui.out(Out::File { run, id, bytes });
            }
            FromHost::Hung { resource, view } => nui.out(Out::Hung {
                run,
                resource,
                view,
            }),
            FromHost::Log { text } => tracing::info!("page: {text}"),
        }
    }
}

/// A file the host asked for: only a file of a page shown, as its index lists it, checked
/// against its hash; the framework's own pages' from this DLL.
pub(super) fn read(nui: &Nui, resource: &str, path: &str) -> Option<Vec<u8>> {
    let builtin = nui
        .builtins
        .lock()
        .ok()
        .and_then(|builtins| builtins.get(resource).copied());
    match builtin {
        Some(page) => page.read(path),
        None => nui
            .pages
            .lock()
            .ok()
            .and_then(|pages| {
                pages
                    .get(resource)
                    .filter(|shown| !shown.held)
                    .map(|shown| shown.page.clone())
            })
            .and_then(|page| page.read(path)),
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
}
