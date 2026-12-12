//! NUI in the game: the pages (`ui_page`) of the server's resources, drawn over the game.
//!
//! The pages run in `romevi-nui.exe`, a process beside the game (crate `romevi-nui`). This
//! module starts it, tells it which pages to show and what the server says to them, and is
//! what the game runtime calls for the picture and with the mouse and keyboard
//! (`romevi_nui_v1`). Resources have no say here: every word to a page comes from the server.
//! The pages' sound follows the game's ([`romevi_nui::audio`]): this side measures the game,
//! the host sets its own sound to match.
use romevi_nui::{
    ipc::{self, FromHost, ToHost},
    shm::Shared,
};
use romevi_session::packet::{ToClient, ToServer};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::BufReader,
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

/// The host program, in `nui\` beside the DLL with the libraries and plugins it loads (an older
/// package has it beside the DLL).
const HOST: &str = "romevi-nui.exe";
const HOST_FOLDER: &str = "nui";

/// What the runtime gives each poll (`romevi_nui_v1`).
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

/// What the runtime gets back: the picture's size and who has the input.
#[repr(C)]
#[derive(Default)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Bit 0: a page has the keyboard. Bit 1: a page has the mouse.
    pub flags: u32,
    pub reserved: u32,
}

/// Results of `romevi_nui_v1`: bytes of a new picture, or one of these.
pub const KEEP: isize = 0;
pub const HIDDEN: isize = -1;

/// What the runtime's last poll said, to tell what changed.
#[derive(Default)]
struct Polled {
    size: (u32, u32),
    pointer: (i32, i32),
    /// The keys and mouse buttons held, with what each key types.
    held: BTreeMap<u32, Option<char>>,
}

struct Nui {
    picture: Shared,
    to_host: Mutex<mpsc::Sender<ToHost>>,
    callbacks: Mutex<mpsc::Receiver<ToServer>>,
    /// Which resources' pages have the focus, and whether with the mouse.
    focus: Mutex<BTreeMap<String, bool>>,
    keys: AtomicBool,
    cursor: AtomicBool,
    /// The picture the runtime was last given.
    shown: AtomicU64,
    polled: Mutex<Polled>,
    /// Pages the host shows, and their versions.
    pages: Mutex<BTreeMap<String, String>>,
    /// Callbacks the server has not answered yet.
    waiting: Mutex<BTreeSet<u64>>,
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
    let mut secret = [0u8; 16];
    getrandom::fill(&mut secret).map_err(|error| error.to_string())?;
    let token = hex::encode(secret);
    let name = format!("romevi-nui-{}-{}", std::process::id(), &token[..8]);
    let picture = Shared::create(&name).map_err(|error| format!("no shared picture: {error}"))?;
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|error| error.to_string())?;
    let address = listener.local_addr().map_err(|error| error.to_string())?;
    let mut command = std::process::Command::new(&path);
    command
        .args(["--control", &address.to_string()])
        .args(["--token", &token])
        .args(["--frame", &name])
        .args(["--width", "1920", "--height", "1080"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window beside the game.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("{} did not start: {error}", path.display()))?;
    let (to_host, outbox) = mpsc::channel::<ToHost>();
    let (called, callbacks) = mpsc::channel::<ToServer>();
    std::thread::Builder::new()
        .name("romevi-nui".into())
        .spawn(move || {
            let result = serve(&listener, &token, outbox, called);
            if let Err(reason) = result {
                tracing::warn!("pages (NUI) stopped: {reason}");
            }
            // The host ends when the game hangs up; make sure of it.
            let _ = child.kill();
            let _ = child.wait();
        })
        .map_err(|error| error.to_string())?;
    tracing::info!("pages (NUI): {} started", path.display());
    Ok(Nui {
        picture,
        to_host: Mutex::new(to_host),
        callbacks: Mutex::new(callbacks),
        focus: Mutex::default(),
        keys: AtomicBool::new(false),
        cursor: AtomicBool::new(false),
        shown: AtomicU64::new(0),
        polled: Mutex::default(),
        pages: Mutex::default(),
        waiting: Mutex::default(),
    })
}

/// The link with the host: its greeting, then the game's words out and its callbacks in.
fn serve(
    listener: &TcpListener,
    token: &str,
    outbox: mpsc::Receiver<ToHost>,
    called: mpsc::Sender<ToServer>,
) -> Result<(), String> {
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let started = std::time::Instant::now();
    let stream = loop {
        match listener.accept() {
            Ok((stream, peer)) if peer.ip().is_loopback() => break stream,
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if started.elapsed() > Duration::from_secs(60) {
                    return Err("the host did not come up".into());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error.to_string()),
        }
    };
    stream
        .set_nonblocking(false)
        .map_err(|error| error.to_string())?;
    let _ = stream.set_nodelay(true);
    let mut input = BufReader::new(stream.try_clone().map_err(|error| error.to_string())?);
    match ipc::read::<FromHost>(&mut input) {
        Ok(Some(FromHost::Hello { token: given })) if given == token => {}
        _ => return Err("something else than the host answered".into()),
    }
    std::thread::Builder::new()
        .name("romevi-nui-in".into())
        .spawn(move || {
            while let Ok(Some(message)) = ipc::read::<FromHost>(&mut input) {
                match message {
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
                    FromHost::Log { text } => tracing::info!("page: {text}"),
                    FromHost::Hello { .. } => {}
                }
            }
        })
        .map_err(|error| error.to_string())?;
    let mut output = stream;
    for message in outbox {
        ipc::write(&mut output, &message).map_err(|error| error.to_string())?;
    }
    let _ = ipc::write(&mut output, &ToHost::Quit);
    Ok(())
}

impl Nui {
    fn send(&self, message: ToHost) {
        if let Ok(to_host) = self.to_host.lock() {
            let _ = to_host.send(message);
        }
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

/// Show `resource`'s page: `version` names it, its files are under `root` by hash and `index`
/// lists them.
pub fn page(resource: &str, version: &str, root: &Path, index: &serde_json::Value) {
    let Some(nui) = nui() else { return };
    if let Ok(mut pages) = nui.pages.lock() {
        pages.insert(resource.to_owned(), version.to_owned());
    }
    nui.send(ToHost::Page {
        resource: resource.to_owned(),
        version: version.to_owned(),
        root: root.to_string_lossy().into_owned(),
        index: index.clone(),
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

/// The pages shown now, and their versions.
pub fn pages() -> BTreeMap<String, String> {
    nui()
        .and_then(|nui| nui.pages.lock().ok().map(|pages| pages.clone()))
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
        return !matches!(packet, ToClient::Native { .. });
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
            if let Ok(mut waiting) = nui.waiting.lock() {
                waiting.remove(&id);
            }
            nui.send(ToHost::Reply { id, status, body });
        }
        ToClient::Native { .. } => return false,
    }
    true
}

/// The callbacks the pages made since the last call, for the server.
pub fn callbacks() -> Vec<ToServer> {
    let Some(nui) = nui() else { return Vec::new() };
    let taken: Vec<ToServer> = nui
        .callbacks
        .lock()
        .map(|callbacks| callbacks.try_iter().take(16).collect())
        .unwrap_or_default();
    if let Ok(mut waiting) = nui.waiting.lock() {
        for callback in &taken {
            if let ToServer::NuiCallback { id, .. } = callback {
                waiting.insert(*id);
            }
        }
    }
    taken
}

/// Whether a page waits for the server's answer: worth asking the server sooner.
pub fn waiting() -> bool {
    nui().is_some_and(|nui| nui.waiting.lock().is_ok_and(|waiting| !waiting.is_empty()))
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

/// The runtime's poll: take the input, give the picture.
///
/// # Safety
/// `input` and `frame` are valid for the call, `input.keys` points to `input.count` values and
/// `buffer` to `capacity` writable bytes.
pub unsafe fn poll(
    input: *const Input,
    frame: *mut Frame,
    buffer: *mut u8,
    capacity: usize,
) -> isize {
    let Some(nui) = nui() else { return HIDDEN };
    if input.is_null() || frame.is_null() || buffer.is_null() {
        return HIDDEN;
    }
    // SAFETY: the caller's contract.
    let (input, frame) = unsafe { (&*input, &mut *frame) };
    if (input.size as usize) < std::mem::size_of::<Input>() || input.version != 1 {
        return HIDDEN;
    }
    let keys: &[u32] = if input.keys.is_null() || input.count == 0 {
        &[]
    } else {
        // SAFETY: the caller's contract; at most 512 are read.
        unsafe { std::slice::from_raw_parts(input.keys, input.count.min(512)) }
    };
    let focus = (
        nui.keys.load(Ordering::Acquire),
        nui.cursor.load(Ordering::Acquire),
    );
    if let Ok(mut polled) = nui.polled.lock() {
        for message in changes(&mut polled, input, keys, focus) {
            nui.send(message);
        }
    }
    frame.flags = u32::from(focus.0) | (u32::from(focus.1) << 1);
    let Some(picture) = nui.picture.peek() else {
        return if nui.shown.load(Ordering::Acquire) == 0 {
            HIDDEN
        } else {
            KEEP
        };
    };
    if !picture.visible && !focus.0 && !focus.1 {
        nui.shown.store(0, Ordering::Release);
        return HIDDEN;
    }
    frame.width = picture.width;
    frame.height = picture.height;
    if nui.shown.load(Ordering::Acquire) == picture.sequence {
        return KEEP;
    }
    // SAFETY: the caller's contract.
    let output = unsafe { std::slice::from_raw_parts_mut(buffer, capacity) };
    match nui.picture.read(output) {
        Some(read) => {
            nui.shown.store(read.sequence, Ordering::Release);
            frame.width = read.width;
            frame.height = read.height;
            (read.width as usize * read.height as usize * 4) as isize
        }
        // Being written, or larger than the runtime takes: next poll.
        None if nui.shown.load(Ordering::Acquire) == 0 => HIDDEN,
        None => KEEP,
    }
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
        let mut frame = Frame::default();
        let mut buffer = [0u8; 16];
        // SAFETY: valid pointers for the call.
        let result = unsafe { poll(&poll_input, &mut frame, buffer.as_mut_ptr(), buffer.len()) };
        assert_eq!(result, HIDDEN);
        assert!(callbacks().is_empty() && pages().is_empty() && !waiting());
        release_focus();
        unload("hud");
    }
}
