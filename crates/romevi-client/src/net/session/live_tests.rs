// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread against a real server program, without the game: a server that is killed and
//! comes back, one that does not, and one that crawls. The launcher is a stand-in that knows
//! `join` and `portal`; the frame is a loop that keeps the time to get back as the game's does
//! ([`reconnect::over_now`]). Each is run by hand, in a process of its own, since a game has one server:
//!
//! ```text
//! set ROMEVI_LIVE_SERVER=<romevi-server.exe>
//! cargo test -p romevi-client --lib live_tests::a_killed_server_that_comes_back -- --ignored --nocapture
//! ```
//!
//! They wait on real clocks, so they are no part of the tests that run by themselves.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, UdpSocket};
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::net::reconnect::{self, LATE, LOST, WINDOW};
use crate::platform::server_watch::SILENT_AFTER;
use crate::platform::session::{Session, Status};
use crate::platform::{launcher, target};

/// A frame of the stand-in game.
const FRAME: Duration = Duration::from_millis(20);
/// The longest a server takes to be ready and the game to be on it.
const JOINS_WITHIN: Duration = Duration::from_secs(60);
/// The stand-in launcher's secret.
const SECRET: [u8; 32] = [7; 32];
/// The page's large file, near the most a page's may have: long enough on its way to be caught there.
const LARGE_FILE: usize = 15 << 20;
/// A server that crawls: it runs this long, then stands still this long, over and over. The
/// connection stays alive, and a file's wait (5 s) ends.
const CRAWL_RUNS: Duration = Duration::from_millis(15);
const CRAWL_RESTS: Duration = Duration::from_millis(700);
const CRAWLS_FOR: Duration = Duration::from_secs(14);

fn mac(text: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(&SECRET).unwrap();
    mac.update(text.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

/// A launcher that lets the game join, and counts how often. Its line.
fn launcher(joins: Arc<AtomicU32>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let line = format!("tcp:{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let joins = Arc::clone(&joins);
            std::thread::spawn(move || {
                let mut answers = stream.try_clone().unwrap();
                for said in BufReader::new(stream).lines().map_while(Result::ok) {
                    let answer = answer(&said, &joins);
                    if answers.write_all(answer.as_bytes()).is_err() {
                        return;
                    }
                }
            });
        }
    });
    line
}

fn answer(said: &str, joins: &AtomicU32) -> String {
    let fields: Vec<&str> = said.split(' ').collect();
    let (number, nonce) = (fields[1], fields[2]);
    if fields[0] == "PING" {
        return format!(
            "OK {number} {}\n",
            mac(&format!("launcher:{number}:{nonce}"))
        );
    }
    let asked: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(fields[4]).unwrap()).unwrap();
    let reply = match asked["op"].as_str() {
        Some("join") => {
            joins.fetch_add(1, Ordering::AcqRel);
            serde_json::json!({"ok": true, "value": {"name": "live"}})
        }
        Some("portal") => serde_json::json!({"ok": true}),
        _ => serde_json::json!({"ok": false, "error": "a stand-in"}),
    };
    let encoded = URL_SAFE_NO_PAD.encode(reply.to_string());
    let proof = mac(&format!("response:{number}:{nonce}:{encoded}"));
    format!("RESPONSE {number} {encoded} {proof}\n")
}

/// The server program, in a folder of its own.
struct Server {
    folder: PathBuf,
    port: u16,
    child: Option<Child>,
}

impl Server {
    fn new() -> Self {
        let port = UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let folder = std::env::temp_dir().join(format!("romevi-live-{}", std::process::id()));
        let page = folder.join("resources/large");
        std::fs::create_dir_all(&page).unwrap();
        std::fs::write(
            folder.join("server.toml"),
            format!(
                "[server]\nname = \"live\"\ndevelopment = true\nmax_players = 2\n\n\
                 [network]\nlisten = \"127.0.0.1:{port}\"\n\n[resources]\nstart = []\n"
            ),
        )
        .unwrap();
        std::fs::write(
            page.join("manifest.toml"),
            "description = 'A page with a large file'\nui_page = 'index.html'\n\
             files = ['index.html', 'large.bin']\n",
        )
        .unwrap();
        std::fs::write(page.join("index.html"), "<!doctype html>").unwrap();
        // Nothing that packs small.
        let mut large = vec![0u8; LARGE_FILE];
        getrandom::fill(&mut large).unwrap();
        std::fs::write(page.join("large.bin"), large).unwrap();
        Self {
            folder,
            port,
            child: None,
        }
    }

    fn start(&mut self) {
        let program = std::env::var_os("ROMEVI_LIVE_SERVER").expect("ROMEVI_LIVE_SERVER");
        let log = std::fs::File::options()
            .create(true)
            .append(true)
            .open(self.folder.join("server.log"))
            .unwrap();
        let child = Command::new(program)
            .current_dir(&self.folder)
            .stdin(Stdio::piped())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        self.child = Some(child);
    }

    /// As when its window is closed or its PC loses power: no goodbye.
    fn kill(&mut self) {
        let mut child = self.child.take().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
    }

    fn command(&mut self, line: &str) {
        let input = self.child.as_mut().unwrap().stdin.as_mut().unwrap();
        writeln!(input, "{line}").unwrap();
        input.flush().unwrap();
    }

    /// The whole program stands still, or goes on.
    fn stand_still(&self, still: bool) {
        #[link(name = "ntdll")]
        unsafe extern "system" {
            fn NtSuspendProcess(process: *mut std::ffi::c_void) -> i32;
            fn NtResumeProcess(process: *mut std::ffi::c_void) -> i32;
        }
        let process = self.child.as_ref().unwrap().as_raw_handle();
        // SAFETY: Windows' own calls, with the handle of a process of this test's own.
        let status = unsafe {
            match still {
                true => NtSuspendProcess(process),
                false => NtResumeProcess(process),
            }
        };
        assert_eq!(status, 0);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let log = std::fs::read_to_string(self.folder.join("server.log")).unwrap_or_default();
        println!("--- the server's log\n{log}");
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A game that has only its session, and a frame that keeps the notice.
struct Game {
    server: Server,
    session: Session,
    joins: Arc<AtomicU32>,
    began: Instant,
    /// What the frame last said: the notice's seconds.
    notice: Option<u64>,
}

impl Game {
    /// On a server of its own.
    fn on_a_server() -> Self {
        let words = tracing_subscriber::fmt().with_writer(std::io::stdout);
        let _ = words.with_ansi(false).try_init();
        let mut server = Server::new();
        let joins = Arc::new(AtomicU32::new(0));
        let line = launcher(Arc::clone(&joins));
        // SAFETY: before any other thread of this process reads the environment.
        unsafe { std::env::set_var("ROMEVI_HOME", server.folder.join("home")) };
        launcher::Link::new(line, &hex::encode(SECRET))
            .unwrap()
            .attach();
        target::switch_to(target::Target {
            server: Some(format!("127.0.0.1:{}", server.port)),
            ..Default::default()
        });
        server.start();
        std::thread::sleep(Duration::from_secs(5));
        let session = Session::start();
        session.free_roam(true);
        let mut game = Self {
            server,
            session,
            joins,
            began: Instant::now(),
            notice: None,
        };
        game.until("on the server", JOINS_WITHIN, |game| {
            game.online().is_some()
        });
        game
    }

    fn say(&self, what: &str) {
        println!("[{:6.1} s] {what}", self.began.elapsed().as_secs_f32());
    }

    fn online(&self) -> Option<u64> {
        match self.session.status() {
            Status::Online { player } => Some(player),
            _ => None,
        }
    }

    /// A frame: why the game would leave the server now.
    fn frame(&mut self) -> Option<String> {
        let now = Instant::now();
        let loss = self.session.watch.look(now);
        let over = loss.and_then(|loss| reconnect::over_now(&loss, false, now));
        let notice = reconnect::seconds_left(&self.session.watch, Instant::now());
        if notice.is_some() != self.notice.is_some() {
            self.say(&match notice {
                Some(seconds) => format!("the notice shows, {seconds} s left"),
                None => "the notice goes".to_owned(),
            });
        }
        self.notice = notice;
        std::thread::sleep(FRAME);
        match self.session.status() {
            Status::Offline(reason) => Some(reason),
            _ => over.map(|over| over.reason),
        }
    }

    /// Frames until `done`: how long that took. The game stays on its server meanwhile.
    fn until(&mut self, what: &str, within: Duration, done: impl Fn(&Self) -> bool) -> Duration {
        let from = Instant::now();
        while !done(self) {
            assert!(from.elapsed() < within, "it did not come: {what}");
            if let Some(reason) = self.frame() {
                panic!("the game left its server before it was {what}: {reason}");
            }
        }
        self.say(what);
        from.elapsed()
    }

    /// Frames for `time`, with nothing wrong.
    fn runs_for(&mut self, time: Duration) {
        let from = Instant::now();
        while from.elapsed() < time {
            assert_eq!(self.frame(), None);
        }
    }
}

/// How long a test waits after the server's death until the notice has to be there.
const NOTICED_WITHIN: Duration = Duration::from_secs(SILENT_AFTER.as_secs() + 2);

#[test]
#[ignore = "runs a real server program"]
fn a_killed_server_that_comes_back() {
    let mut game = Game::on_a_server();
    // Alone on it, and long past the silence that counts.
    game.runs_for(SILENT_AFTER * 2);
    assert_eq!(game.notice, None, "a quiet server is no lost one");
    game.server.kill();
    game.say("the server was killed");
    let noticed = game.until("noticed", NOTICED_WITHIN, |game| game.notice.is_some());
    println!("noticed after {noticed:?}");
    game.runs_for(Duration::from_secs(12));
    game.server.start();
    game.say("the server started again");
    game.until("on the server again", WINDOW, |game| {
        game.online().is_some() && game.notice.is_none()
    });
    assert_eq!(game.joins.load(Ordering::Acquire), 2, "joined again once");
    game.runs_for(SILENT_AFTER * 2);
    game.session.leave();
}

#[test]
#[ignore = "runs a real server program"]
fn a_killed_server_that_does_not_come_back() {
    let mut game = Game::on_a_server();
    game.server.kill();
    game.say("the server was killed");
    let from = Instant::now();
    let reason = loop {
        if let Some(reason) = game.frame() {
            break reason;
        }
        assert!(
            from.elapsed() < NOTICED_WITHIN + WINDOW + LATE,
            "it stays for ever"
        );
    };
    game.say(&format!("the game leaves: {reason}"));
    assert_eq!(reason, LOST);
    assert!(from.elapsed() >= WINDOW, "the whole time was given");
}

/// The fault of the owner's run: the files stream's wait ended while a server was slow, and the
/// session hung for ever.
#[test]
#[ignore = "runs a real server program"]
fn a_server_that_crawls_while_a_page_is_on_its_way() {
    let mut game = Game::on_a_server();
    game.runs_for(Duration::from_secs(3));
    game.server.command("ensure large");
    let from = Instant::now();
    while from.elapsed() < CRAWLS_FOR {
        game.server.stand_still(true);
        game.runs_for(CRAWL_RESTS);
        game.server.stand_still(false);
        std::thread::sleep(CRAWL_RUNS);
    }
    game.say("the server is quick again");
    // The session goes on, and the page's files come after all.
    let kept = game.server.folder.join("home");
    game.until("the page's files are here", SILENT_AFTER * 4, |_| {
        bytes_under(&kept) >= LARGE_FILE as u64
    });
    game.runs_for(SILENT_AFTER * 2);
    assert!(game.online().is_some() && game.notice.is_none());
    game.session.leave();
}

fn bytes_under(folder: &std::path::Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(meta) if meta.is_dir() => bytes_under(&entry.path()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}
