// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A made-up launcher, and the game's end, for the overlay's host: start `romevi-nui.exe` as the
//! launcher does (`--social-start`), answer its page from a folder, open its two links as the game
//! does, and give it input.
//!
//! ```text
//! cargo run -p romevi-nui --example social -- <romevi-nui.exe> <folder> [<width>x<height>]
//! cargo run -p romevi-nui --example social -- <romevi-nui.exe> --check
//! cargo run -p romevi-nui --example social -- <romevi-nui.exe> --measure [<busy threads>]
//! ```
//!
//! The program may be `romevi-nui-start.exe` beside it instead, as the launcher prefers.
//!
//! With a folder, commands come on standard input, a JSON object a line, and each is answered
//! with a line: `{"game": <a word of the game's>}`, `{"launcher": <a word of the launcher's>}`,
//! `{"shot": "file.bgra"}` (the newest picture as it is), `{"asks": true}` (the cursor and how
//! often it asked to close) and `{"quit": true}`. What the host says is printed as it comes, and
//! the page's calls are answered `{"ok": true}`.
//!
//! `--check` shows `examples/pages/social` instead and goes through the whole contract by itself:
//! the page's files, a call and its error, a change told, what the pictures are of, typing, a held
//! key, pasting, copying, the cursor, closing, and an end when the launcher goes.

//!
//! `--measure` says how long a start and the openings after it take, full and compact, with that many
//! threads of this program keeping the processor busy meanwhile (a game that compiles its shaders).

use romevi_nui::{
    ipc,
    shm::Shared,
    social::{
        PICTURE_CLOSED, PICTURE_OPEN,
        ipc::{Cursor, FromSocial, Input, Starting, ToSocial},
    },
};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, channel},
    },
    time::{Duration, Instant},
};

/// The longest wait for anything the host does.
const LONGEST_WAIT: Duration = Duration::from_secs(30);
const LOOK_EVERY: Duration = Duration::from_millis(2);

/// The host as the launcher and the game have it.
struct Host {
    child: Child,
    to_host: Arc<Mutex<ChildStdin>>,
    /// Everything it said, but its files, which are answered.
    said: Receiver<FromSocial>,
    picture: Shared,
    input: File,
    /// The name the game opens its input by.
    input_name: String,
}

/// A file of the page in `folder`; nothing outside it.
fn file(folder: &Path, path: &str) -> Option<Vec<u8>> {
    let inside = !path.contains("..") && !path.contains(':') && !path.contains('\\');
    std::fs::read(folder.join(path)).ok().filter(|_| inside)
}

impl Host {
    fn start(program: &str, folder: PathBuf, (width, height): (&str, &str)) -> Self {
        let small = Path::new(program)
            .file_stem()
            .is_some_and(|name| name == "romevi-nui-start");
        let mut child = Command::new(program)
            .args((!small).then_some("--social-start"))
            .args(["--width", width, "--height", height])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the program does not start");
        let to_host = Arc::new(Mutex::new(child.stdin.take().unwrap()));
        let mut from_host = BufReader::new(child.stdout.take().unwrap());
        let started: Starting = ipc::read(&mut from_host)
            .expect("its first line")
            .expect("it ended at once");
        println!("{}", json!(started));
        let Starting::Started { picture, input, .. } = started else {
            std::process::exit(1);
        };
        let (saying, said) = channel();
        let answering = Arc::clone(&to_host);
        std::thread::spawn(move || {
            while let Ok(Some(word)) = ipc::read::<FromSocial>(&mut from_host) {
                if let FromSocial::Read { id, path } = &word {
                    let bytes = file(&folder, path);
                    let size = bytes.as_ref().map(|bytes| bytes.len() as u64);
                    let mut to_host = answering.lock().unwrap();
                    let _ = ipc::write(&mut *to_host, &ToSocial::File { id: *id, size });
                    if let Some(bytes) = bytes {
                        let _ = ipc::write_bytes(&mut *to_host, &bytes);
                    }
                }
                if saying.send(word).is_err() {
                    return;
                }
            }
        });
        Self {
            child,
            to_host,
            said,
            // As the game opens them: the picture to read alone.
            picture: Shared::open(&picture).expect("the picture"),
            input: File::options().write(true).open(&input).expect("the input"),
            input_name: input,
        }
    }

    /// Say `word` as the launcher.
    fn launcher(&self, word: &ToSocial) {
        ipc::write(&mut *self.to_host.lock().unwrap(), word).expect("the host is gone");
    }

    /// Say `word` as the game.
    fn game(&mut self, word: &Input) {
        ipc::write(&mut self.input, word).expect("the host is gone");
    }

    fn key(&mut self, key: u32, text: Option<&str>, paste: Option<&str>) {
        for down in [true, false] {
            self.game(&Input::Key {
                key,
                down,
                text: text.map(str::to_owned),
                paste: paste.filter(|_| down).map(str::to_owned),
            });
        }
    }

    /// The next call or copy the host tells of; its other words are printed.
    fn next(&self) -> FromSocial {
        loop {
            match self
                .said
                .recv_timeout(LONGEST_WAIT)
                .expect("the host fell silent")
            {
                FromSocial::Alive { .. } | FromSocial::Read { .. } => {}
                FromSocial::Log { text } => println!("log: {text}"),
                word => return word,
            }
        }
    }

    /// The page calls `name`, which is answered `body` (`ok`, or as an error): its arguments.
    fn called(&self, name: &str, ok: bool, body: Value) -> Value {
        match self.next() {
            FromSocial::Call {
                id,
                name: called,
                args,
            } if called == name => {
                self.launcher(&ToSocial::Reply { id, ok, body });
                args
            }
            other => panic!("not the call {name}: {other:?}"),
        }
    }
}

/// Wait until `done`, or fail saying `what` did not come.
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(begun.elapsed() < LONGEST_WAIT, "it did not come: {what}");
        std::thread::sleep(LOOK_EVERY);
    }
    println!("ok: {what}");
}

/// The latest picture is of `state`, and shows something.
fn is_of(host: &Host, state: u32) -> bool {
    host.picture
        .peek()
        .is_some_and(|picture| picture.state == state && picture.visible)
}

/// Virtual keys: Backspace, V and Control.
const BACKSPACE: u32 = 0x08;
const V: u32 = 0x56;
const C: u32 = 0x43;
const A: u32 = 0x41;
const CONTROL: u32 = 0x11;

fn check(program: &str) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/pages/social");
    let mut host = Host::start(program, folder, ("1920", "1080"));
    // The page's first call, with letters that do not fit a header as they are.
    let args = host.called("hello", true, json!({"name": "\u{5e9}"}));
    assert_eq!(args, json!({"text": "\u{e9}\u{20ac} %"}));
    assert_eq!(
        host.called("said", true, Value::Null),
        json!({"name": "\u{5e9}"})
    );
    // It calls one that fails.
    host.called("fails", false, json!("not today"));
    assert_eq!(
        host.called("said", true, Value::Null),
        json!([422, "not today"])
    );
    println!("ok: calls, their answers and their errors");
    // It waits for changes.
    host.launcher(&ToSocial::Changed);
    assert_eq!(host.called("changed", true, Value::Null), json!(1));
    println!("ok: a change told");
    // What it may not reach: a server's page, the portal's own calls.
    assert_eq!(host.called("reached", true, Value::Null), json!([]));
    println!("ok: no other address");
    until("a toast's picture, closed", || is_of(&host, PICTURE_CLOSED));

    host.game(&Input::Resize {
        width: 3840,
        height: 2160,
    });
    host.game(&Input::Shown { open: true });
    until("the overlay's picture, open", || is_of(&host, PICTURE_OPEN));
    until("1080p for a 4K frame", || {
        let picture = host.picture.peek();
        picture.is_some_and(|picture| (picture.width, picture.height) == (1920, 1080))
    });
    // The page's text field lies at the top left; places are the game's frame's.
    host.game(&Input::MouseMove { x: 200.0, y: 60.0 });
    until("the text cursor", || {
        Cursor::of(host.picture.cursor()) == Cursor::Text
    });
    for down in [true, false] {
        host.game(&Input::MouseButton { button: 0, down });
    }
    typing(&mut host);

    let closes = host.picture.closes();
    host.key(0x1b, None, None);
    until("Escape asks the game to close", || {
        host.picture.closes() == closes + 1
    });
    host.game(&Input::Shown { open: false });
    until("the toast's picture again", || is_of(&host, PICTURE_CLOSED));

    // The game goes and another comes: the same host is there for it.
    let Host {
        mut child,
        to_host,
        picture,
        input,
        input_name,
        said,
    } = host;
    drop(input);
    let mut another = None;
    until("the input opened again", || {
        another = File::options().write(true).open(&input_name).ok();
        another.is_some()
    });
    let mut another = another.unwrap();
    ipc::write(&mut another, &Input::Shown { open: true }).unwrap();
    until("the overlay for another game", || {
        picture
            .peek()
            .is_some_and(|picture| picture.state == PICTURE_OPEN)
    });
    // The launcher goes: so does the host.
    // The reading thread holds the pipe too: the word ends it as closing would.
    let _ = ipc::write(&mut *to_host.lock().unwrap(), &ToSocial::Quit);
    until("the host ends with the launcher", || {
        child.try_wait().unwrap().is_some()
    });
    drop(said);
    println!("all of it");
}

/// How often `--measure` opens the overlay, and how long it rests before each.
const OPENINGS: usize = 10;
const BETWEEN: Duration = Duration::from_secs(2);

/// Threads that keep the processor busy until this program ends.
fn keep_busy(threads: usize) {
    for _ in 0..threads {
        std::thread::spawn(|| {
            let mut number = 1u64;
            loop {
                number = std::hint::black_box(number.wrapping_mul(6_364_136_223_846_793_005) + 1);
            }
        });
    }
}

/// How long until the latest picture is of `state`.
fn takes(host: &Host, state: u32) -> u128 {
    let begun = Instant::now();
    while host
        .picture
        .peek()
        .is_none_or(|picture| picture.state != state)
    {
        assert!(begun.elapsed() < LONGEST_MEASURED, "no picture of {state}");
        // The page's calls are left unanswered; what the host logs is said.
        for word in host.said.try_iter() {
            if let FromSocial::Log { text } = word {
                println!("log: {text}");
            }
        }
        std::thread::sleep(LOOK_EVERY);
    }
    begun.elapsed().as_millis()
}

/// The longest wait for a picture on a busy processor.
const LONGEST_MEASURED: Duration = Duration::from_secs(300);

fn measure(program: &str, threads: usize) {
    keep_busy(threads);
    println!("{threads} busy threads");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/pages/social");
    let begun = Instant::now();
    let mut host = Host::start(program, folder, ("1920", "1080"));
    println!("its links after {} ms", begun.elapsed().as_millis());
    takes(&host, PICTURE_CLOSED);
    println!("its first picture after {} ms", begun.elapsed().as_millis());
    let mut opened = Vec::new();
    for _ in 0..OPENINGS {
        std::thread::sleep(BETWEEN);
        host.game(&Input::Shown { open: true });
        opened.push(takes(&host, PICTURE_OPEN));
        host.game(&Input::Shown { open: false });
        takes(&host, PICTURE_CLOSED);
    }
    println!("openings of a host that runs, in ms: {opened:?}");
    host.launcher(&ToSocial::Quit);
    let _ = host.child.wait();
}

/// Typing in the page's field, which calls `typed` with its text after every change.
fn typing(host: &mut Host) {
    let typed = |host: &mut Host, what: &str, text: &str| {
        let args = host.called("typed", true, Value::Null);
        assert_eq!(args, json!(text), "{what}");
        println!("ok: {what}");
    };
    host.key(0x51, Some("@"), None);
    typed(host, "a character", "@");
    // Control and V, with the player's clipboard.
    host.game(&Input::Key {
        key: CONTROL,
        down: true,
        text: None,
        paste: None,
    });
    host.key(V, None, Some("pasted"));
    typed(host, "pasting", "@pasted");
    // Control with A and with C: all of it, copied.
    host.key(A, None, None);
    host.key(C, None, None);
    let copied = host.next();
    assert_eq!(
        copied,
        FromSocial::Copy {
            text: "@pasted".into()
        }
    );
    println!("ok: copying");
    host.game(&Input::Key {
        key: CONTROL,
        down: false,
        text: None,
        paste: None,
    });
    // All is selected: X takes its place. Held, it repeats by itself.
    let held = |down| Input::Key {
        key: 0x58,
        down,
        text: Some("x".into()),
        paste: None,
    };
    host.game(&held(true));
    typed(host, "over a selection", "x");
    typed(host, "a held key", "xx");
    typed(host, "a held key, on", "xxx");
    host.game(&held(false));
    // What was on its way when it was let go.
    host.key(BACKSPACE, None, None);
    loop {
        let args = host.called("typed", true, Value::Null);
        let count = args.as_str().unwrap().len();
        if count <= 3 {
            println!("ok: let go, and one taken back ({count} left)");
            return;
        }
        host.key(BACKSPACE, None, None);
    }
}

fn commands(host: &mut Host) {
    let mut buffer = vec![0u8; 1920 * 1080 * 4];
    for line in std::io::stdin().lock().lines() {
        let command: Value = serde_json::from_str(&line.unwrap()).expect("a command as JSON");
        let answer = if let Some(word) = command.get("game") {
            host.game(&serde_json::from_value(word.clone()).expect("a word of the game's"));
            json!(true)
        } else if let Some(word) = command.get("launcher") {
            host.launcher(&serde_json::from_value(word.clone()).expect("a launcher's word"));
            json!(true)
        } else if let Some(path) = command["shot"].as_str() {
            host.picture.read(&mut buffer).map_or(Value::Null, |read| {
                let length = read.width as usize * read.height as usize * 4;
                std::fs::write(path, &buffer[..length]).unwrap();
                json!({"width": read.width, "height": read.height, "state": read.state})
            })
        } else if command["asks"] == true {
            json!({"cursor": host.picture.cursor(), "closes": host.picture.closes()})
        } else {
            return;
        };
        for word in host.said.try_iter() {
            if let FromSocial::Call { id, .. } = &word {
                host.launcher(&ToSocial::Reply {
                    id: *id,
                    ok: true,
                    body: json!({"ok": true}),
                });
            }
            if !matches!(word, FromSocial::Alive { .. }) {
                println!("{}", json!({ "host": word }));
            }
        }
        println!("{}", json!({ "answer": answer }));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [program, option] if option == "--check" => check(program),
        [program, option, rest @ ..] if option == "--measure" => {
            let threads = rest.first().map_or(Ok(0), |count| count.parse());
            measure(program, threads.expect("a number of threads"));
        }
        [program, folder, rest @ ..] => {
            let size = rest.first().map_or("1920x1080", String::as_str);
            let size = size.split_once('x').expect("a size as 1920x1080");
            let mut host = Host::start(program, folder.into(), size);
            commands(&mut host);
            host.launcher(&ToSocial::Quit);
            let _ = host.child.wait();
        }
        _ => {
            eprintln!(
                "usage: social <romevi-nui.exe> (<folder> [<width>x<height>] | --check | --measure [<busy threads>])"
            );
            std::process::exit(2);
        }
    }
}
