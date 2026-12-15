// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! NUI in the game: the pages (`ui_page`) of the server's resources, drawn over the game.
//!
//! The pages run in `romevi-nui.exe`, a process beside the game (crate `romevi-nui`). This
//! module starts it, tells it which pages to show and what the server says to them, and is
//! what the game runtime calls with the mouse and keyboard (`romevi_input_v1`); `crate::compose`
//! draws the picture into the game's frames (`romevi_present_v1`). Resources have no say here:
//! every word to a page comes from the server.
//! The pages' sound follows the game's ([`romevi_nui::audio`]): this side measures the game,
//! the host sets its own sound to match.
//!
//! The host runs locked down ([`romevi_nui::launch`]) and reads nothing of the player's: the
//! files of a page are read here, from the cache, when the host asks for one of a page it
//! shows. A host that stops answering, crashes, or has a page whose script never returns is
//! ended and started again (without that page, until its resource sends it again); five
//! times in ten minutes and the pages are off for the rest of the game. Pages come one after
//! another as they download: a start waits until they stop coming, and a host started without
//! the network a page's sites need is started again once for all of them ([`Arrivals`]). One
//! host runs at a time.
//!
//! The framework has pages of its own too ([`Builtin`]: the profile prompt,
//! `crate::profile_prompt`), shown the same way, whose files are in this DLL.
use romevi_nui::{
    ipc::{self, FromHost, ToHost},
    launch,
    shm::Shared,
};
use romevi_session::{
    packet::{ToClient, ToServer},
    resource::{
        hash,
        ui::{UiFile, UiIndex},
        ui_cache::Page,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io::{BufReader, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// The host program, in `nui\` beside the DLL with the libraries and plugins it loads (an older
/// package has it beside the DLL).
const HOST: &str = "romevi-nui.exe";
const HOST_FOLDER: &str = "nui";

/// What the runtime gives each poll (`romevi_input_v1`).
#[repr(C)]
pub struct Input {
    pub size: u32,
    pub version: u32,
    pub keys: *const u32,
    pub count: usize,
    pub flags: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub wheel: i32,
    pub dpi: u32,
}

// The runtime's ABI: 56 bytes.
const _: () = assert!(std::mem::size_of::<Input>() == 56);

/// The answer to `romevi_input_v1`: a page has the keyboard (the game gets no keys) ...
pub const KEYBOARD: u32 = 1;
/// ... a page has the mouse (the game's camera rests and the cursor shows).
pub const POINTER: u32 = 2;

/// What the runtime's last poll said, to tell what changed.
#[derive(Default)]
struct Polled {
    size: (u32, u32),
    pointer: (i32, i32),
    /// The keys and mouse buttons held, with what each key types.
    held: BTreeMap<u32, Option<char>>,
    /// Keys held while a page had the keyboard ([`kept_from_game`]).
    kept: BTreeSet<u32>,
    /// The keys log said they are kept from the game.
    told_kept: bool,
    escape: EscapeHold,
}

/// Escape (its virtual key).
const ESCAPE: u32 = 0x1B;
/// Escape held this long takes the keyboard and mouse back from the server's pages.
pub const ESCAPE_HOLD: Duration = Duration::from_secs(5);

/// Escape held while a page has the focus, counted from when it went down: held for
/// [`ESCAPE_HOLD`], the player takes the keyboard and mouse back. Let go sooner, it starts over.
#[derive(Default)]
struct EscapeHold {
    since: Option<Instant>,
}

impl EscapeHold {
    /// One poll: whether Escape is `held` (and reaches the pages), whether a page has the focus.
    /// True once a hold reaches [`ESCAPE_HOLD`]; then the hold starts over.
    fn poll(&mut self, held: bool, focused: bool, now: Instant) -> bool {
        if !held || !focused {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        if now.saturating_duration_since(since) >= ESCAPE_HOLD {
            self.since = None;
            return true;
        }
        false
    }
}

/// The keys a page had stay away from the game until they are let go: a page that closes on
/// Escape or Enter loses the keyboard while the key is still down, and the game would take it
/// as a fresh press (its pause menu, its jump). While a page has the keyboard the keys held are
/// noted; after, true while any of those is still held. Mouse buttons are the mouse's.
fn kept_from_game(polled: &mut Polled, keyboard: bool, keys: &[u32]) -> bool {
    let held: BTreeSet<u32> = keys
        .iter()
        .map(|key| key & 0xff)
        .filter(|code| !matches!(code, 0 | 1 | 2 | 4))
        .collect();
    if keyboard {
        polled.kept = held;
        return false;
    }
    polled.kept.retain(|code| held.contains(code));
    !polled.kept.is_empty()
}

/// What the supervisor ([`supervise`]) does with the host.
enum Out {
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
struct Shown {
    page: Page,
    /// Its server, as the host names it.
    server: String,
    /// It stopped answering: left out until its resource sends it again.
    held: bool,
}

impl Shown {
    fn message(&self) -> ToHost {
        ToHost::Page {
            resource: self.page.resource.clone(),
            version: self.page.version.clone(),
            server: self.server.clone(),
            index: serde_json::to_value(&self.page.index).unwrap_or_default(),
        }
    }
}

/// A page of the framework's own, not a resource's: its files are in this DLL, and its server
/// is [`BUILTIN_SERVER`], which no server's cache folder is named (those are `s` and hex).
pub struct Builtin {
    /// The name it goes by, as a resource's page would: one no resource takes.
    pub resource: &'static str,
    /// Its files, by path; the first is the page shown.
    pub files: &'static [(&'static str, &'static [u8])],
}

/// The server the framework's own pages are from.
const BUILTIN_SERVER: &str = "romevi";

impl Builtin {
    fn index(&self) -> UiIndex {
        UiIndex {
            page: self
                .files
                .first()
                .map(|(path, _)| (*path).to_owned())
                .unwrap_or_default(),
            files: self
                .files
                .iter()
                .map(|(path, bytes)| UiFile {
                    path: (*path).to_owned(),
                    size: bytes.len(),
                    hash: hash(bytes),
                })
                .collect(),
            sites: Vec::new(),
        }
    }

    fn message(&self) -> ToHost {
        let index = serde_json::to_value(self.index()).unwrap_or_default();
        ToHost::Page {
            resource: self.resource.to_owned(),
            version: hash(index.to_string().as_bytes()),
            server: BUILTIN_SERVER.to_owned(),
            index,
        }
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| bytes.to_vec())
    }
}

/// Restarts allowed in [`RESTART_WINDOW`] before the pages are off for the game.
const RESTARTS: usize = 5;
const RESTART_WINDOW: Duration = Duration::from_secs(600);
/// How long a host may take to say it runs, then go without saying it.
const FIRST_ALIVE: Duration = Duration::from_secs(60);
const ALIVE: Duration = Duration::from_secs(15);
/// Pages arrive one after another as they download (one a turn of the session): the host is
/// started, or started again for the network, once none has come for [`SETTLE`], or after
/// [`SETTLE_MOST`] of them, so that a server's pages make one start, not one each.
const SETTLE: Duration = Duration::from_millis(300);
const SETTLE_MOST: Duration = Duration::from_secs(3);
/// A host still starting (it has not said it runs yet) is not ended to be started again for
/// the network, unless it takes this long.
const STARTING: Duration = Duration::from_secs(10);
/// How long a host asked to quit has before it is ended.
const QUIT: Duration = Duration::from_secs(2);

/// Pages arriving, and whether they have stopped.
#[derive(Clone, Copy, Debug, Default)]
struct Arrivals {
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Arrivals {
    fn arrived(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    /// Some arrived that nothing has been done about yet.
    fn waiting(&self) -> bool {
        self.first.is_some()
    }

    /// None came for [`SETTLE`], or they have been coming for [`SETTLE_MOST`] (or none came).
    fn settled(&self, now: Instant) -> bool {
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
fn restart_for_network(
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
fn settle(
    outbox: &mpsc::Receiver<Out>,
    backlog: &mut VecDeque<Out>,
    mut arrivals: Arrivals,
) -> bool {
    loop {
        // What is queued already counts first.
        loop {
            match outbox.try_recv() {
                Ok(Out::Page(_)) => arrivals.arrived(Instant::now()),
                Ok(other) => backlog.push_back(other),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            }
        }
        if arrivals.settled(Instant::now()) {
            return true;
        }
        match outbox.recv_timeout(Duration::from_millis(50)) {
            Ok(Out::Page(_)) => arrivals.arrived(Instant::now()),
            Ok(other) => backlog.push_back(other),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return false,
        }
    }
}

struct Nui {
    picture: Shared,
    to_host: Mutex<mpsc::Sender<Out>>,
    callbacks: Mutex<mpsc::Receiver<ToServer>>,
    /// Which resources' pages have the focus, and whether with the mouse.
    focus: Mutex<BTreeMap<String, bool>>,
    keys: AtomicBool,
    cursor: AtomicBool,
    polled: Mutex<Polled>,
    /// Pages shown, by resource.
    pages: Mutex<BTreeMap<String, Shown>>,
    /// The framework's own pages shown, by name.
    builtins: Mutex<BTreeMap<&'static str, &'static Builtin>>,
    /// Resources whose page the player took the focus back from, for the server.
    released: Mutex<Vec<String>>,
}

/// Whether the host keeps strict handle checks: the player's switch, on unless it says `0`.
fn strict_handles() -> bool {
    std::env::var(crate::settings::PAGES_STRICT_HANDLES).as_deref() != Ok("0")
}

// SAFETY: the shared picture is plain memory behind atomics; everything else is behind locks.
unsafe impl Sync for Nui {}

static NUI: OnceLock<Option<Nui>> = OnceLock::new();

fn nui() -> Option<&'static Nui> {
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
    if let Some(path) = std::env::var_os("ROMEVI_NUI_HOST") {
        return Some(PathBuf::from(path));
    }
    let dll = PathBuf::from(std::env::var_os("ROMEVI_CLIENT_DLL")?);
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

/// Why a host's run ended.
enum Ended {
    /// To start one with the network a page needs: not counted.
    Restart,
    /// It crashed, hung or had a page that did: counted.
    Failed(String),
    /// It cannot be started here.
    Off(String),
    /// The game closed the pages.
    Closed,
}

/// Keep a host running for the game, starting it again when it fails.
fn supervise(
    program: &std::path::Path,
    outbox: &mpsc::Receiver<Out>,
    called: &mpsc::Sender<ToServer>,
) {
    // `NUI` is set when `launch` returns, a moment after this thread starts.
    let nui = loop {
        if let Some(nui) = nui() {
            break nui;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let mut failures: VecDeque<Instant> = VecDeque::new();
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
        let ended = nui.run(program, outbox, &mut backlog, called, run);
        // Whatever the pages showed and held goes with the host (ended by now: see
        // `launch::Host`'s Drop).
        nui.picture.write(1, 1, false, &[0; 4]);
        release_focus();
        if let Ok(mut polled) = nui.polled.lock() {
            polled.size = (0, 0);
        }
        match ended {
            Ended::Restart => {}
            Ended::Closed => return,
            Ended::Off(reason) => {
                tracing::warn!("pages (NUI) are off: {reason}");
                return;
            }
            Ended::Failed(reason) => {
                tracing::warn!("pages (NUI): {reason}; starting them again");
                let now = Instant::now();
                failures.retain(|at| now.duration_since(*at) < RESTART_WINDOW);
                failures.push_back(now);
                if failures.len() >= RESTARTS {
                    tracing::warn!(
                        "pages (NUI) are off for this game: they failed {RESTARTS} times in ten minutes"
                    );
                    return;
                }
            }
        }
    }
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
    fn run(
        &self,
        program: &std::path::Path,
        outbox: &mpsc::Receiver<Out>,
        backlog: &mut VecDeque<Out>,
        called: &mpsc::Sender<ToServer>,
        run: u64,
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
            strict_handles: strict_handles(),
        };
        let host = match launch::start(program, &self.picture, &options) {
            Ok(host) => host,
            // Not a host that failed: one that cannot start. Nothing to retry.
            Err(reason) => return Ended::Off(reason),
        };
        match host.isolation {
            launch::Isolation::Container => tracing::info!(
                "pages (NUI): {} started in its sandbox{}, strict handle checks {}",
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
                 of it): only the engine's own limits hold",
                program.display()
            ),
        }
        let started = Instant::now();
        // Milliseconds since `started` when it last said it runs; 0: not yet.
        let alive = Arc::new(AtomicU64::new(0));
        let reader = match host.from_host.try_clone() {
            Ok(reader) => reader,
            Err(error) => return Ended::Failed(format!("the host's pipe: {error}")),
        };
        let (heard, called) = (Arc::clone(&alive), called.clone());
        let listening = std::thread::Builder::new()
            .name("romevi-nui-in".into())
            .spawn(move || listen(reader, &heard, started, &called, run));
        if let Err(error) = listening {
            return Ended::Failed(format!("the host's pipe: {error}"));
        }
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
                return Ended::Failed("the host stopped".into());
            }
        }
        // Pages that list sites, come while this host has no network.
        let mut arrivals = Arrivals::default();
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
                        return Ended::Failed("the host stopped".into());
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
                            return Ended::Failed("the host stopped".into());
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
                        return Ended::Failed("the host stopped".into());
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
                        return Ended::Failed(format!(
                            "the page of {resource} stopped answering (its script does not \
                             return); it is left out until its resource sends it again"
                        ));
                    }
                }
                // An earlier host's: its file or its hung page are nothing to this one.
                Ok(Out::File { .. } | Out::Hung { .. }) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ended::Closed,
            }
            let _ = output.flush();
            if let Some(code) = host.ended() {
                return Ended::Failed(format!("the host ended (code {code:#x})"));
            }
            let last = alive.load(Ordering::Acquire);
            let silent = if last == 0 {
                started.elapsed() > FIRST_ALIVE
            } else {
                started
                    .elapsed()
                    .saturating_sub(Duration::from_millis(last))
                    > ALIVE
            };
            if silent {
                host.kill();
                return Ended::Failed("the host stopped answering".into());
            }
            if arrivals.waiting() {
                if !self.wants_network() {
                    // The pages that wanted it went.
                    arrivals = Arrivals::default();
                } else if restart_for_network(
                    true,
                    network,
                    &arrivals,
                    last != 0,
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
    alive: &AtomicU64,
    started: Instant,
    called: &mpsc::Sender<ToServer>,
    run: u64,
) {
    let mut input = BufReader::new(reader);
    while let Ok(Some(message)) = ipc::read::<FromHost>(&mut input) {
        let Some(nui) = nui() else { return };
        match message {
            FromHost::Alive => {
                let since = started.elapsed().as_millis().max(1) as u64;
                alive.store(since, Ordering::Release);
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
    fn out(&self, out: Out) {
        if let Ok(to_host) = self.to_host.lock() {
            let _ = to_host.send(out);
        }
    }

    fn send(&self, message: ToHost) {
        self.out(Out::Say(message));
    }

    fn refocus(&self) {
        let (keys, cursor) = self
            .focus
            .lock()
            .map(|focus| (!focus.is_empty(), focus.values().any(|cursor| *cursor)))
            .unwrap_or_default();
        self.keys.store(keys, Ordering::Release);
        self.cursor.store(cursor, Ordering::Release);
    }
}

/// Show a page, downloaded. Its server is named by where its files are kept (each server
/// has a cache folder of its own), so that its address, and its storage, are the server's.
pub fn page(page: &Page) {
    let Some(nui) = nui() else { return };
    let server = format!("s{}", &hash(page.root().to_string_lossy().as_bytes())[..16]);
    let shown = Shown {
        page: page.clone(),
        server,
        held: false,
    };
    if let Ok(mut pages) = nui.pages.lock() {
        pages.insert(page.resource.clone(), shown);
    }
    // The supervisor shows it, or starts the host again with the network it lists sites for:
    // once for all the pages that arrive in a row.
    nui.out(Out::Page(page.resource.clone()));
}

/// The resource stopped, or the game left the server: its page goes, with its focus.
pub fn unload(resource: &str) {
    let Some(nui) = nui() else { return };
    if let Ok(mut pages) = nui.pages.lock() {
        pages.remove(resource);
    }
    if let Ok(mut focus) = nui.focus.lock() {
        focus.remove(resource);
    }
    nui.refocus();
    nui.send(ToHost::Unload {
        resource: resource.to_owned(),
    });
}

/// Show one of the framework's own pages (starting the host when it is not running). `false`
/// when pages cannot be shown in this game.
pub fn show_builtin(page: &'static Builtin) -> bool {
    if !start() {
        return false;
    }
    let Some(nui) = nui() else { return false };
    let new = nui
        .builtins
        .lock()
        .is_ok_and(|mut builtins| builtins.insert(page.resource, page).is_none());
    if new {
        nui.send(page.message());
    }
    true
}

/// The framework's own page goes, with its focus.
pub fn remove_builtin(resource: &str) {
    let Some(nui) = nui() else { return };
    let removed = nui
        .builtins
        .lock()
        .is_ok_and(|mut builtins| builtins.remove(resource).is_some());
    if !removed {
        return;
    }
    if let Ok(mut focus) = nui.focus.lock() {
        focus.remove(resource);
    }
    nui.refocus();
    nui.send(ToHost::Unload {
        resource: resource.to_owned(),
    });
}

/// The pages shown now (or left out), and their versions.
pub fn pages() -> BTreeMap<String, String> {
    nui()
        .and_then(|nui| {
            nui.pages.lock().ok().map(|pages| {
                pages
                    .iter()
                    .map(|(resource, shown)| (resource.clone(), shown.page.version.clone()))
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// No page has the focus any more (the connection was lost: the server starts over).
pub fn release_focus() {
    let Some(nui) = nui() else { return };
    let focused: Vec<String> = nui
        .focus
        .lock()
        .map(|mut focus| std::mem::take(&mut *focus).into_keys().collect())
        .unwrap_or_default();
    nui.refocus();
    for resource in focused {
        nui.send(ToHost::Focus {
            resource,
            focus: false,
            cursor: false,
        });
    }
}

impl Nui {
    /// The player held Escape: the server's pages let go of the keyboard and mouse now, and
    /// the server is told which ([`released`]). The framework's own pages keep theirs.
    fn let_go(&self) {
        let builtins: BTreeSet<&str> = self
            .builtins
            .lock()
            .map(|builtins| builtins.keys().copied().collect())
            .unwrap_or_default();
        let resources: Vec<String> = self
            .focus
            .lock()
            .map(|mut focus| {
                let resources: Vec<String> = focus
                    .keys()
                    .filter(|resource| !builtins.contains(resource.as_str()))
                    .cloned()
                    .collect();
                for resource in &resources {
                    focus.remove(resource);
                }
                resources
            })
            .unwrap_or_default();
        if resources.is_empty() {
            return;
        }
        self.refocus();
        tracing::info!(
            "Escape held {} s: the keyboard and mouse were taken back from the page of {}",
            ESCAPE_HOLD.as_secs(),
            resources.join(", ")
        );
        for resource in &resources {
            self.send(ToHost::Focus {
                resource: resource.clone(),
                focus: false,
                cursor: false,
            });
        }
        if let Ok(mut released) = self.released.lock() {
            released.extend(resources);
        }
    }
}

/// The resources whose page the player took the keyboard and mouse back from (holding Escape)
/// since the last call, for the server.
pub fn released() -> Vec<String> {
    nui()
        .and_then(|nui| {
            nui.released
                .lock()
                .ok()
                .map(|mut r| std::mem::take(&mut *r))
        })
        .unwrap_or_default()
}

/// What the server said to a page. `false`: not for pages.
pub fn deliver(packet: ToClient) -> bool {
    let Some(nui) = nui() else {
        return matches!(
            packet,
            ToClient::NuiMessage { .. } | ToClient::NuiFocus { .. } | ToClient::NuiReply { .. }
        );
    };
    match packet {
        ToClient::NuiMessage { resource, data } => nui.send(ToHost::Message { resource, data }),
        ToClient::NuiFocus {
            resource,
            focus,
            cursor,
        } => {
            if let Ok(mut focused) = nui.focus.lock() {
                if focus {
                    focused.insert(resource.clone(), cursor);
                } else {
                    focused.remove(&resource);
                }
            }
            nui.refocus();
            nui.send(ToHost::Focus {
                resource,
                focus,
                cursor,
            });
        }
        ToClient::NuiReply { id, status, body } => {
            nui.send(ToHost::Reply { id, status, body });
        }
        _ => return false,
    }
    true
}

/// The callbacks the pages made since the last call, for the server.
pub fn callbacks() -> Vec<ToServer> {
    let Some(nui) = nui() else { return Vec::new() };
    nui.callbacks
        .lock()
        .map(|callbacks| callbacks.try_iter().take(16).collect())
        .unwrap_or_default()
}

/// The server could not be asked: answer the page so it does not hang.
pub fn fail(id: u64, status: u16, reason: &str) {
    let _ = deliver(ToClient::NuiReply {
        id,
        status,
        body: serde_json::json!({ "error": reason }),
    });
}

/// What changed between two polls, as words for the host. Keys are Windows virtual keys with
/// the character they type above bit 8; 1, 2 and 4 are the mouse buttons.
fn changes(polled: &mut Polled, input: &Input, keys: &[u32], focus: (bool, bool)) -> Vec<ToHost> {
    let mut out = Vec::new();
    let (keyboard, cursor) = focus;
    if input.width != 0 && input.height != 0 && polled.size != (input.width, input.height) {
        polled.size = (input.width, input.height);
        out.push(ToHost::Resize {
            width: input.width,
            height: input.height,
        });
    }
    // Not in front, or the runtime's own menu is open: the pages get nothing, and let go.
    let blocked = input.flags != 0;
    if cursor && !blocked && input.x >= 0 && input.y >= 0 && polled.pointer != (input.x, input.y) {
        polled.pointer = (input.x, input.y);
        out.push(ToHost::MouseMove {
            x: input.x as f32,
            y: input.y as f32,
        });
    }
    if cursor && !blocked && input.wheel != 0 {
        // A notch (120) scrolls a page about a hundred pixels.
        out.push(ToHost::Wheel {
            delta: input.wheel as f32 * (100.0 / 120.0),
        });
    }
    let mut held = BTreeMap::new();
    if !blocked {
        for key in keys {
            let (code, text) = (key & 0xff, char::from_u32(key >> 8).filter(|c| *c != '\0'));
            let button = matches!(code, 1 | 2 | 4);
            if (button && cursor) || (!button && keyboard && code != 0) {
                held.insert(code, text.filter(|c| !c.is_control()));
            }
        }
    }
    let word = |code: u32, down: bool, text: Option<char>| match code {
        1 => ToHost::MouseButton { button: 0, down },
        4 => ToHost::MouseButton { button: 1, down },
        2 => ToHost::MouseButton { button: 2, down },
        _ => ToHost::Key {
            key: code,
            down,
            text: text.map(String::from),
        },
    };
    for (code, text) in &polled.held {
        if !held.contains_key(code) {
            out.push(word(*code, false, *text));
        }
    }
    for (code, text) in &held {
        if !polled.held.contains_key(code) {
            out.push(word(*code, true, *text));
        }
    }
    polled.held = held;
    out
}

/// The pages' picture, for `crate::compose` to draw; `None` without a host.
pub fn picture() -> Option<&'static Shared> {
    nui().map(|nui| &nui.picture)
}

/// Whether a page has the focus (then the pages are drawn even when nothing on them shows).
pub fn focused() -> bool {
    nui().is_some_and(|nui| nui.keys.load(Ordering::Acquire) || nui.cursor.load(Ordering::Acquire))
}

/// The keys of the runtime's poll, for in-game functions (`crate::ingame`): none while the
/// game is not in front or its menu is open, or a page has the keyboard (`taken`, what
/// [`input`] answered).
///
/// # Safety
/// As [`input`].
pub unsafe fn keys_for_functions(input: *const Input, taken: u32) {
    if input.is_null() {
        return;
    }
    // SAFETY: the caller's contract.
    let input = unsafe { &*input };
    if (input.size as usize) < std::mem::size_of::<Input>() || input.version != 1 {
        return;
    }
    let keys: &[u32] = if input.keys.is_null() || input.count == 0 {
        &[]
    } else {
        // SAFETY: the caller's contract; at most 512 are read.
        unsafe { std::slice::from_raw_parts(input.keys, input.count.min(512)) }
    };
    crate::ingame::input(keys, input.flags != 0 || taken & KEYBOARD != 0);
    crate::prompts::keys_used(keys, input.x, input.y, input.wheel);
}

/// The runtime's poll: take the input, and say who has it ([`KEYBOARD`], [`POINTER`]).
///
/// # Safety
/// `input` is valid for the call and `input.keys` points to `input.count` values.
pub unsafe fn input(input: *const Input) -> u32 {
    let Some(nui) = nui() else { return 0 };
    if input.is_null() {
        return 0;
    }
    // SAFETY: the caller's contract.
    let input = unsafe { &*input };
    if (input.size as usize) < std::mem::size_of::<Input>() || input.version != 1 {
        return 0;
    }
    let keys: &[u32] = if input.keys.is_null() || input.count == 0 {
        &[]
    } else {
        // SAFETY: the caller's contract; at most 512 are read.
        unsafe { std::slice::from_raw_parts(input.keys, input.count.min(512)) }
    };
    let Ok(mut polled) = nui.polled.lock() else {
        return 0;
    };
    // Escape held for a while takes the keyboard and mouse back from the pages, whatever they
    // show (a page that took the focus and shows nothing cannot hold the player). A short
    // press reaches the page as any key does.
    let escape = input.flags == 0 && keys.iter().any(|key| key & 0xff == ESCAPE);
    if polled.escape.poll(escape, focused(), Instant::now()) {
        nui.let_go();
    }
    // Pages that are not being drawn over the game (none to show, or the runtime cannot draw
    // them) hold nothing, whatever their focus.
    let focus = if crate::compose::drawn_lately() {
        (
            nui.keys.load(Ordering::Acquire),
            nui.cursor.load(Ordering::Acquire),
        )
    } else {
        (false, false)
    };
    for message in changes(&mut polled, input, keys, focus) {
        nui.send(message);
    }
    let kept = kept_from_game(&mut polled, focus.0, keys) && input.flags == 0;
    if kept && !polled.told_kept && crate::ingame::keys_log() {
        tracing::info!(
            "keys: the page let go of the keyboard; the game gets it once {} {} let go",
            polled
                .kept
                .iter()
                .map(|code| format!("0x{code:02X}"))
                .collect::<Vec<_>>()
                .join(", "),
            if polled.kept.len() == 1 { "is" } else { "are" }
        );
    }
    polled.told_kept = kept;
    (if focus.0 || kept { KEYBOARD } else { 0 }) | (if focus.1 { POINTER } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(keys: &[u32], x: i32, y: i32, wheel: i32, flags: u32) -> Input {
        Input {
            size: std::mem::size_of::<Input>() as u32,
            version: 1,
            keys: keys.as_ptr(),
            count: keys.len(),
            flags,
            x,
            y,
            width: 1280,
            height: 720,
            wheel,
            dpi: 96,
        }
    }

    #[test]
    fn pages_get_the_input_only_while_they_have_the_focus() {
        let mut polled = Polled::default();
        let keys = [u32::from(b'A') | (u32::from('a') << 8), 1];
        // No focus: the size only.
        assert_eq!(
            changes(
                &mut polled,
                &input(&keys, 10, 20, 120, 0),
                &keys,
                (false, false)
            ),
            [ToHost::Resize {
                width: 1280,
                height: 720
            }]
        );
        // The keyboard without the mouse: keys, no pointer and no buttons.
        assert_eq!(
            changes(
                &mut polled,
                &input(&keys, 10, 20, 0, 0),
                &keys,
                (true, false)
            ),
            [ToHost::Key {
                key: 65,
                down: true,
                text: Some("a".into())
            }]
        );
        // With the mouse: the pointer, the wheel and the button; the key is still held.
        assert_eq!(
            changes(
                &mut polled,
                &input(&keys, 10, 20, -120, 0),
                &keys,
                (true, true)
            ),
            [
                ToHost::MouseMove { x: 10.0, y: 20.0 },
                ToHost::Wheel { delta: -100.0 },
                ToHost::MouseButton {
                    button: 0,
                    down: true
                },
            ]
        );
        // Unchanged: nothing to say.
        assert!(
            changes(
                &mut polled,
                &input(&keys, 10, 20, 0, 0),
                &keys,
                (true, true)
            )
            .is_empty()
        );
        // The window is no longer in front: everything held is let go.
        assert_eq!(
            changes(
                &mut polled,
                &input(&keys, 11, 20, 0, 2),
                &keys,
                (true, true)
            ),
            [
                ToHost::MouseButton {
                    button: 0,
                    down: false
                },
                ToHost::Key {
                    key: 65,
                    down: false,
                    text: Some("a".into())
                },
            ]
        );
        // Focus lost: a key still down on the keyboard is not the page's.
        let mut polled = Polled::default();
        changes(&mut polled, &input(&keys, 1, 1, 0, 0), &keys, (true, true));
        let released = changes(
            &mut polled,
            &input(&keys, 1, 1, 0, 0),
            &keys,
            (false, false),
        );
        assert_eq!(released.len(), 2);
        assert!(polled.held.is_empty());
    }

    #[test]
    fn escape_held_five_seconds_lets_go_and_a_shorter_hold_starts_over() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut hold = EscapeHold::default();
        // Held from 0 with a page focused, polled every 8 ms: nothing at 4.9 s ...
        let mut ms = 0;
        while ms <= 4_900 {
            assert!(!hold.poll(true, true, at(ms)), "{ms} ms");
            ms += 8;
        }
        assert!(!hold.poll(true, true, at(4_999)));
        // ... at 5 s it lets go, once.
        assert!(hold.poll(true, true, at(5_000)));
        assert!(!hold.poll(true, true, at(5_008)));
        // Let go at 4.9 s: the next hold counts from its own start.
        let mut hold = EscapeHold::default();
        assert!(!hold.poll(true, true, at(0)));
        assert!(!hold.poll(true, true, at(4_900)));
        assert!(!hold.poll(false, true, at(4_908)));
        assert!(!hold.poll(true, true, at(5_000)));
        assert!(!hold.poll(true, true, at(9_999)));
        assert!(hold.poll(true, true, at(10_000)));
        // Without a page that has the focus, Escape is the game's: nothing is counted.
        let mut hold = EscapeHold::default();
        assert!(!hold.poll(true, false, at(0)));
        assert!(!hold.poll(true, false, at(6_000)));
        assert!(!hold.poll(true, true, at(6_008)));
        assert!(hold.poll(true, true, at(11_008)));
    }

    #[test]
    fn a_key_a_page_had_stays_away_from_the_game_until_it_is_let_go() {
        let mut polled = Polled::default();
        let escape = [ESCAPE];
        // The page has the keyboard: nothing is kept (the page's focus takes it anyway).
        assert!(!kept_from_game(&mut polled, true, &[]));
        assert!(!kept_from_game(&mut polled, true, &escape));
        // Escape closed the page; the server let go of the focus while it is still down: the
        // game does not get it as a fresh press (its pause menu), nor does W pressed meanwhile.
        assert!(kept_from_game(&mut polled, false, &escape));
        assert!(kept_from_game(
            &mut polled,
            false,
            &[ESCAPE, u32::from(b'W')]
        ));
        // Escape let go: the game has the keyboard again, W included.
        assert!(!kept_from_game(&mut polled, false, &[u32::from(b'W')]));
        assert!(!kept_from_game(&mut polled, false, &escape));
        // Mouse buttons are the mouse's, never kept.
        assert!(!kept_from_game(&mut polled, true, &[1, 2]));
        assert!(!kept_from_game(&mut polled, false, &[1, 2]));
        // Nothing was held when the page let go: the game has it at once.
        assert!(!kept_from_game(&mut polled, true, &[]));
        assert!(!kept_from_game(&mut polled, false, &escape));
    }

    #[test]
    fn without_a_host_nothing_is_shown_and_nothing_breaks() {
        // The host was never started in the test environment.
        let keys = [];
        let poll_input = input(&keys, 0, 0, 0, 0);
        // SAFETY: valid pointers for the call.
        assert_eq!(unsafe { super::input(&poll_input) }, 0);
        assert!(picture().is_none() && !focused());
        assert!(callbacks().is_empty() && pages().is_empty() && released().is_empty());
        release_focus();
        unload("hud");
        remove_builtin("__romevi-profile");
    }

    #[test]
    fn pages_arriving_in_a_row_settle_once_they_stop_or_after_a_while() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // Nothing arrived: nothing to wait for.
        let mut arrivals = Arrivals::default();
        assert!(!arrivals.waiting() && arrivals.settled(start));
        // Five pages, one a turn of the session, as a server's pages come after a join.
        for ms in [0, 40, 80, 120, 160] {
            arrivals.arrived(at(ms));
            assert!(arrivals.waiting() && !arrivals.settled(at(ms)));
        }
        assert!(!arrivals.settled(at(160) + SETTLE - Duration::from_millis(1)));
        assert!(arrivals.settled(at(160) + SETTLE));
        // Pages that never stop coming hold a start back only so long.
        let mut arrivals = Arrivals::default();
        let mut ms = 0;
        while at(ms) < start + SETTLE_MOST {
            arrivals.arrived(at(ms));
            assert!(!arrivals.settled(at(ms)));
            ms += 100;
        }
        arrivals.arrived(start + SETTLE_MOST);
        assert!(arrivals.settled(start + SETTLE_MOST));
    }

    #[test]
    fn the_host_is_started_again_for_the_network_once_and_only_when_it_lacks_it() {
        let start = Instant::now();
        let mut arrivals = Arrivals::default();
        arrivals.arrived(start);
        let later = start + SETTLE;
        let up = Duration::from_secs(1);
        // A page lists sites, the host has no network, the pages stopped, the host runs.
        assert!(restart_for_network(true, false, &arrivals, true, up, later));
        // The host already has the network (it was started after the pages came): no
        // restart, however many pages that list sites arrive.
        assert!(!restart_for_network(true, true, &arrivals, true, up, later));
        // No page shown lists sites any more (they went).
        assert!(!restart_for_network(
            false, false, &arrivals, true, up, later
        ));
        // Nothing arrived that asks for it.
        assert!(!restart_for_network(
            true,
            false,
            &Arrivals::default(),
            true,
            up,
            later
        ));
        // Pages are still arriving: wait for the last of them.
        assert!(!restart_for_network(
            true, false, &arrivals, true, up, start
        ));
        // The host is still starting: not ended under way ...
        assert!(!restart_for_network(
            true,
            false,
            &arrivals,
            false,
            Duration::from_secs(2),
            later
        ));
        // ... unless it takes too long to.
        assert!(restart_for_network(
            true, false, &arrivals, false, STARTING, later
        ));
    }

    #[test]
    fn a_start_waits_for_the_pages_and_keeps_the_other_words() {
        let (out, outbox) = mpsc::channel();
        let page = |name: &str| Out::Page(name.to_owned());
        // Queued before the start: two pages and a word for them.
        out.send(page("chat")).unwrap();
        out.send(Out::Say(ToHost::Focus {
            resource: "chat".into(),
            focus: true,
            cursor: false,
        }))
        .unwrap();
        out.send(page("hud")).unwrap();
        // Three more, one a turn. The thread says the longest gap it really left between
        // pages: on a machine too busy to keep gaps well under SETTLE, a quiet came in
        // between and settling early was right, so only the backlog is checked then.
        let sender = out.clone();
        let more = std::thread::spawn(move || {
            let mut last = Instant::now();
            let mut longest = Duration::ZERO;
            for name in ["map", "phone", "bank"] {
                std::thread::sleep(Duration::from_millis(60));
                sender.send(Out::Page(name.to_owned())).unwrap();
                longest = longest.max(last.elapsed());
                last = Instant::now();
            }
            longest
        });
        let began = Instant::now();
        let mut backlog = VecDeque::new();
        assert!(settle(&outbox, &mut backlog, Arrivals::default()));
        let longest = more.join().unwrap();
        if longest < SETTLE / 2 {
            // It waited for the last page (sent 180 ms in) and the quiet after it.
            assert!(began.elapsed() >= Duration::from_millis(180) + SETTLE);
            assert!(outbox.try_recv().is_err());
        }
        while outbox.try_recv().is_ok() {}
        // The pages are shown by the start itself; the word is kept for the host.
        assert_eq!(backlog.len(), 1);
        assert!(matches!(
            backlog.front(),
            Some(Out::Say(ToHost::Focus { resource, .. })) if resource == "chat"
        ));
        // Nothing arriving: no wait.
        let began = Instant::now();
        assert!(settle(&outbox, &mut backlog, Arrivals::default()));
        assert!(began.elapsed() < SETTLE);
        // The game closed the pages.
        drop(out);
        assert!(!settle(&outbox, &mut backlog, Arrivals::default()));
    }

    #[test]
    fn a_builtin_page_lists_its_files_as_a_resource_page_would() {
        static PAGE: Builtin = Builtin {
            resource: "__romevi-test",
            files: &[("index.html", b"<p>hi</p>"), ("style.css", b"p{}")],
        };
        let ToHost::Page {
            resource,
            version,
            server,
            index,
        } = PAGE.message()
        else {
            panic!("not a page");
        };
        assert_eq!(
            (resource.as_str(), server.as_str()),
            ("__romevi-test", "romevi")
        );
        assert_eq!(version, hash(index.to_string().as_bytes()));
        // The host reads the index as it reads a resource's.
        let index = UiIndex::parse(index.to_string().as_bytes()).unwrap();
        assert_eq!(index.page, "index.html");
        assert_eq!(index.file("style.css").unwrap().hash, hash(b"p{}"));
        assert_eq!(PAGE.read("index.html").unwrap(), b"<p>hi</p>");
        assert!(PAGE.read("other.js").is_none());
    }
}
