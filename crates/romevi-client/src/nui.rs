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
//! times in ten minutes and the pages are off for the rest of the game.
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
    collections::{BTreeMap, VecDeque},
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
}

/// What the supervisor ([`supervise`]) does with the host.
enum Out {
    Say(ToHost),
    /// A file the host asked for, read here.
    File {
        id: u64,
        bytes: Option<Vec<u8>>,
    },
    /// Start the host again (a page needs the network it was started without).
    Restart,
    /// That resource's page stopped answering: end the host, start it without it.
    Hung(String),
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
    /// The host was started with the network.
    network: AtomicBool,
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
        network: AtomicBool::new(false),
    })
}

/// Why a host's run ended.
enum Ended {
    /// Asked to (a page needs the network): not counted.
    Restart,
    /// It crashed, hung or had a page that did: counted.
    Failed(String),
    /// It cannot be started here.
    Off(String),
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
    loop {
        let ended = nui.run(program, outbox, called);
        // Whatever the pages showed and held goes with the host.
        nui.picture.write(1, 1, false, &[0; 4]);
        release_focus();
        if let Ok(mut polled) = nui.polled.lock() {
            polled.size = (0, 0);
        }
        match ended {
            Ended::Restart => {}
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
    /// One run of the host: start it, show the pages, carry the words both ways, watch it.
    fn run(
        &self,
        program: &std::path::Path,
        outbox: &mpsc::Receiver<Out>,
        called: &mpsc::Sender<ToServer>,
    ) -> Ended {
        let network = self.pages.lock().is_ok_and(|pages| {
            pages
                .values()
                .any(|shown| !shown.held && !shown.page.index.sites.is_empty())
        });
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
        };
        let host = match launch::start(program, &self.picture, &options) {
            Ok(host) => host,
            // Not a host that failed: one that cannot start. Nothing to retry.
            Err(reason) => return Ended::Off(reason),
        };
        self.network.store(network, Ordering::Release);
        match host.isolation {
            launch::Isolation::Container => tracing::info!(
                "pages (NUI): {} started in its sandbox{}",
                program.display(),
                if network {
                    ", with the sites pages list"
                } else {
                    ", without network"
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
            .spawn(move || listen(reader, &heard, started, &called));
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
        loop {
            match outbox.recv_timeout(Duration::from_millis(250)) {
                Ok(Out::Say(message)) => {
                    if ipc::write(&mut output, &message).is_err() {
                        return Ended::Failed("the host stopped".into());
                    }
                }
                Ok(Out::File { id, bytes }) => {
                    let size = bytes.as_ref().map(|bytes| bytes.len() as u64);
                    let written =
                        ipc::write(&mut output, &ToHost::File { id, size }).and_then(|()| {
                            bytes.map_or(Ok(()), |bytes| ipc::write_bytes(&mut output, &bytes))
                        });
                    if written.is_err() {
                        return Ended::Failed("the host stopped".into());
                    }
                }
                Ok(Out::Restart) => return Ended::Restart,
                Ok(Out::Hung(resource)) => {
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
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ended::Restart,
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
        }
    }
}

/// The host's words, as they come: callbacks for the server, files to read, the log, and
/// whether it runs.
fn listen(
    reader: std::fs::File,
    alive: &AtomicU64,
    started: Instant,
    called: &mpsc::Sender<ToServer>,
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
                nui.out(Out::File { id, bytes });
            }
            FromHost::Hung { resource } => nui.out(Out::Hung(resource)),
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
    let message = shown.message();
    let restart = !page.index.sites.is_empty() && !nui.network.load(Ordering::Acquire);
    if let Ok(mut pages) = nui.pages.lock() {
        pages.insert(page.resource.clone(), shown);
    }
    // A page that lists sites, and a host started without the network: start it again (with
    // every page, this one too).
    nui.out(if restart {
        Out::Restart
    } else {
        Out::Say(message)
    });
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
    if let Ok(mut polled) = nui.polled.lock() {
        for message in changes(&mut polled, input, keys, focus) {
            nui.send(message);
        }
    }
    (if focus.0 { KEYBOARD } else { 0 }) | (if focus.1 { POINTER } else { 0 })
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
    fn without_a_host_nothing_is_shown_and_nothing_breaks() {
        // The host was never started in the test environment.
        let keys = [];
        let poll_input = input(&keys, 0, 0, 0, 0);
        // SAFETY: valid pointers for the call.
        assert_eq!(unsafe { super::input(&poll_input) }, 0);
        assert!(picture().is_none() && !focused());
        assert!(callbacks().is_empty() && pages().is_empty());
        release_focus();
        unload("hud");
        remove_builtin("__romevi-profile");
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
