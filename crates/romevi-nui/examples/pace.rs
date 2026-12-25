// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How smooth a page is over a game that presents this many frames a second (generated ones
//! counted): a stand-in presenter gives the host input, takes its pictures as the framework does,
//! and reads from each when its content was made.
//!
//! ```text
//! cargo run -p romevi-nui --example pace -- <romevi-nui.exe> (overlay|pages) [<presented a second>]... [--free] [--card] [--busy <threads>]
//! ```
//!
//! For each rate, with `examples/pages/pace`: a panel sliding, the pointer moved over a page that
//! stands still, the list scrolled by notches of the wheel, nothing at all,
//! and a long page of servers scrolled all the time. `--free` does not
//! tell the host of the frames presented, as a game from before that did not. `--card` keeps the
//! graphics card busy all the time meanwhile, as a game does that it holds back; `--busy` that many threads the processor, above normal
//! priority, as the game's. What it prints:
//!
//! - `pictures`: new pictures taken a second; `repeated`: presented frames that showed the one
//!   before again, of all;
//! - `age`: from the page's script to the present that shows it first or again, average/worst, in ms;
//! - `uneven`: how far the content's step from one presented frame to the next is from the time
//!   between them, average, in ms: 0 is as smooth as the game;
//! - `input`: from a word of input to the present that shows what it did, average/worst, in ms;
//! - `taking`: what the presenting thread spends to take a picture, average/worst, in ms;
//! - `host`: the processor time the host used, in percent of one processor.

use romevi_nui::{
    ipc::{self, FromHost, ToHost},
    launch::{self, Options},
    shm::{Picture, Shared, clock as clock_of_frames},
    social::ipc::{FromSocial, Input, Starting, ToSocial},
};
use romevi_session::nui::UiIndex;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const SIZE: (u32, u32) = (1920, 1080);
/// How long each thing is measured, and how long it runs before.
const MEASURED: Duration = Duration::from_secs(5);
const SETTLES: Duration = Duration::from_millis(1200);
/// The rates measured when none is given.
const RATES: [u32; 3] = [60, 120, 165];
/// The page's key that starts and stops its panel.
const ANIMATE: u32 = 0x41;
/// The one that makes the list a long page of servers.
const LONG: u32 = 0x4c;
/// Where the page's squares are, in the middle of each.
const TIME_AT: usize = 8;
const POINTER_AT: usize = 40;
const SCROLLED_AT: usize = 72;
const SQUARE_ROW: usize = 8;
/// A place on the list, and beside everything.
const ON_LIST: (f32, f32) = (1500.0, 500.0);
/// A notch of the wheel each this many milliseconds.
const NOTCH_EVERY: Duration = Duration::from_millis(400);
const NOTCH_PIXELS: f32 = 100.0;

/// The host as the game has it.
enum Host {
    Overlay { input: File, picture: Shared },
    Pages { host: launch::Host, picture: Shared },
}

/// What the game says to either.
enum Word {
    Move(f32, f32),
    Wheel(f32),
    Key(u32, bool),
    Frame,
}

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/pages/pace")
}

/// A program waited for once it has ended.
struct Ends(std::process::Child);

impl Drop for Ends {
    fn drop(&mut self) {
        let _ = self.0.wait();
    }
}

fn overlay(program: &str) -> Host {
    let mut child = Command::new(program)
        .args(["--social-start", "--width", "1920", "--height", "1080"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the program does not start");
    let mut to_host = child.stdin.take().unwrap();
    let mut from_host = BufReader::new(child.stdout.take().unwrap());
    let started: Starting = ipc::read(&mut from_host).unwrap().unwrap();
    let Starting::Started { picture, input, .. } = started else {
        panic!("it cannot be started: {started:?}");
    };
    std::thread::spawn(move || {
        // The starting program ends with its host.
        let _starts = Ends(child);
        while let Ok(Some(word)) = ipc::read::<FromSocial>(&mut from_host) {
            match word {
                FromSocial::Read { id, path } => {
                    let bytes = std::fs::read(folder().join(path)).ok();
                    let size = bytes.as_ref().map(|bytes| bytes.len() as u64);
                    let _ = ipc::write(&mut to_host, &ToSocial::File { id, size });
                    if let Some(bytes) = bytes {
                        let _ = ipc::write_bytes(&mut to_host, &bytes);
                    }
                }
                FromSocial::Log { text } => println!("  log: {text}"),
                _ => {}
            }
        }
    });
    let mut input = File::options().write(true).open(input).unwrap();
    ipc::write(&mut input, &Input::Shown { open: true }).unwrap();
    Host::Overlay {
        input,
        picture: Shared::open(&picture).unwrap(),
    }
}

fn pages(program: &str) -> Host {
    let mut files = BTreeMap::new();
    for name in ["index.html", "style.css", "page.js"] {
        files.insert(name.to_owned(), std::fs::read(folder().join(name)).unwrap());
    }
    let index = UiIndex::build("index.html", &files).unwrap();
    let picture = Shared::create().unwrap();
    let options = Options {
        network: false,
        width: SIZE.0,
        height: SIZE.1,
        limits: launch::Limits::default(),
        strict_handles: false,
        priority: launch::Priority::AboveNormal,
    };
    let host = launch::start(Path::new(program), &picture, &options).unwrap();
    let mut from_host = BufReader::new(host.from_host.try_clone().unwrap());
    let mut answers = host.to_host.try_clone().unwrap();
    let mut to_host = host.to_host.try_clone().unwrap();
    let page = ToHost::Page {
        resource: "pace".into(),
        version: "1".into(),
        server: "space".into(),
        index: serde_json::to_value(&index).unwrap(),
    };
    ipc::write(&mut to_host, &page).unwrap();
    let focus = ToHost::Focus {
        resource: "pace".into(),
        focus: true,
        cursor: true,
    };
    ipc::write(&mut to_host, &focus).unwrap();
    std::thread::spawn(move || {
        while let Ok(Some(word)) = ipc::read::<FromHost>(&mut from_host) {
            match word {
                FromHost::Read { id, path, .. } => {
                    let bytes = index.file(&path).and_then(|file| files.get(&file.path));
                    let size = bytes.map(|bytes| bytes.len() as u64);
                    let _ = ipc::write(&mut answers, &ToHost::File { id, size });
                    if let Some(bytes) = bytes {
                        let _ = ipc::write_bytes(&mut answers, bytes);
                    }
                }
                FromHost::Log { text } => println!("  log: {text}"),
                _ => {}
            }
        }
    });
    Host::Pages { host, picture }
}

/// What a letter's `key` types.
fn letter(key: u32) -> Option<String> {
    char::from_u32(key).map(|key| key.to_ascii_lowercase().to_string())
}

impl Host {
    fn picture(&self) -> &Shared {
        match self {
            Host::Overlay { picture, .. } | Host::Pages { picture, .. } => picture,
        }
    }

    fn say(&mut self, word: &Word) {
        let said = match self {
            Host::Overlay { input, .. } => ipc::write(
                input,
                &match *word {
                    Word::Move(x, y) => Input::MouseMove { x, y },
                    Word::Wheel(delta) => Input::Wheel { delta },
                    Word::Key(key, down) => Input::Key {
                        key,
                        down,
                        text: letter(key),
                        paste: None,
                    },
                    Word::Frame => Input::Frame {
                        at: clock_of_frames(),
                    },
                },
            ),
            Host::Pages { host, .. } => ipc::write(
                &mut host.to_host,
                &match *word {
                    Word::Move(x, y) => ToHost::MouseMove { x, y },
                    Word::Wheel(delta) => ToHost::Wheel { delta },
                    Word::Key(key, down) => ToHost::Key {
                        key,
                        down,
                        text: letter(key),
                    },
                    Word::Frame => ToHost::Frame {
                        at: clock_of_frames(),
                    },
                },
            ),
        };
        said.expect("the host is gone");
    }
}

/// The time the page's script has, in milliseconds, as much of it as a square holds.
fn clock() -> f64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    (since.as_micros() % (0x0100_0000 * 1000)) as f64 / 1000.0
}

/// This thread's priority.
fn set_priority(priority: windows::Win32::System::Threading::THREAD_PRIORITY) {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
    // SAFETY: this thread's own pseudo-handle.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), priority) };
}

/// `threads` threads that each keep a processor busy until this program ends, as the game's raised
/// ones; this one, which presents, runs over them.
fn keep_busy(threads: u32) {
    use windows::Win32::System::Threading::{
        THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_HIGHEST,
    };
    set_priority(THREAD_PRIORITY_HIGHEST);
    for _ in 0..threads {
        std::thread::spawn(|| {
            set_priority(THREAD_PRIORITY_ABOVE_NORMAL);
            let mut spun = 0u64;
            loop {
                spun = std::hint::black_box(spun.wrapping_add(1));
            }
        });
    }
}

/// Keep the graphics card busy until this program ends: compute work, two pieces of it on their way at
/// any time, each some milliseconds long.
fn keep_card_busy() {
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::core::{PCSTR, s};
    #[link(name = "d3dcompiler")]
    unsafe extern "system" {
        fn D3DCompile(
            source: *const u8,
            size: usize,
            name: PCSTR,
            defines: *const std::ffi::c_void,
            include: *mut std::ffi::c_void,
            entry: PCSTR,
            target: PCSTR,
            flags: u32,
            effect: u32,
            code: *mut Option<windows::Win32::Graphics::Direct3D::ID3DBlob>,
            errors: *mut *mut std::ffi::c_void,
        ) -> i32;
    }
    const WORK: &str = "RWBuffer<float> made : register(u0);
        [numthreads(64, 1, 1)] void main(uint3 id : SV_DispatchThreadID) {
            float value = id.x;
            for (uint turn = 0; turn < 1500; turn++) value = sin(value) * 1.7 + cos(value + turn);
            made[id.x % 64] = value;
        }";
    const GROUPS: u32 = 8000;
    const ON_THEIR_WAY: usize = 2;
    std::thread::spawn(|| {
        // SAFETY: plain Direct3D 11 on objects of this thread's own.
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                Default::default(),
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .unwrap();
            let (device, context) = (device.unwrap(), context.unwrap());
            let mut code = None;
            D3DCompile(
                WORK.as_ptr(),
                WORK.len(),
                s!("busy"),
                std::ptr::null(),
                std::ptr::null_mut(),
                s!("main"),
                s!("cs_5_0"),
                0,
                0,
                &mut code,
                std::ptr::null_mut(),
            );
            let code = code.expect("the work does not compile");
            let bytes = std::slice::from_raw_parts(
                code.GetBufferPointer().cast::<u8>(),
                code.GetBufferSize(),
            );
            let mut shader = None;
            device
                .CreateComputeShader(bytes, None, Some(&mut shader))
                .unwrap();
            let query = D3D11_QUERY_DESC {
                Query: D3D11_QUERY_EVENT,
                MiscFlags: 0,
            };
            let mut ends = std::collections::VecDeque::new();
            context.CSSetShader(&shader.unwrap(), None);
            loop {
                let mut end = None;
                device.CreateQuery(&query, Some(&mut end)).unwrap();
                let end = end.unwrap();
                context.Dispatch(GROUPS, 1, 1);
                context.End(&end);
                context.Flush();
                ends.push_back(end);
                if ends.len() > ON_THEIR_WAY {
                    let first = ends.pop_front().unwrap();
                    let mut done = 0u32;
                    while context
                        .GetData(&first, Some((&raw mut done).cast()), 4, 0)
                        .is_err()
                        || done == 0
                    {
                        std::thread::sleep(Duration::from_micros(500));
                    }
                }
            }
        }
    });
}

/// Average and worst.
#[derive(Default)]
struct Measure {
    count: u32,
    total: f64,
    worst: f64,
}

impl Measure {
    fn add(&mut self, value: f64) {
        self.count += 1;
        self.total += value;
        self.worst = self.worst.max(value);
    }

    fn average(&self) -> f64 {
        self.total / f64::from(self.count.max(1))
    }

    fn said(&self) -> String {
        match self.count {
            0 => "-".to_owned(),
            _ => format!("{:.1}/{:.1}", self.average(), self.worst),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    Slides,
    Points,
    Scrolls,
    Nothing,
    /// A long list scrolled all the time.
    Browses,
}

/// In this order: the long list stays once it is made, so a program measures one rate with it.
const DOINGS: [Doing; 5] = [
    Doing::Slides,
    Doing::Points,
    Doing::Scrolls,
    Doing::Nothing,
    Doing::Browses,
];

/// The game's side: when it presents, and the picture it holds.
struct Game {
    host: Host,
    free: bool,
    every: Duration,
    next: Instant,
    memory: Vec<u8>,
    held: Option<Picture>,
    taking: Measure,
    taken: u32,
}

impl Game {
    /// The number in the square around `at` of the picture held.
    fn number(&self, at: usize) -> u32 {
        let pitch = (SIZE.0 as usize * 4).next_multiple_of(256);
        let pixel = &self.memory[SQUARE_ROW * pitch + at * 4..][..3];
        u32::from(pixel[2]) << 16 | u32::from(pixel[1]) << 8 | u32::from(pixel[0])
    }

    /// Wait for the next present, say `words` first as the input poll does, then take the newest
    /// picture. Whether there was one.
    fn present(&mut self, words: &[Word]) -> bool {
        while Instant::now() + Duration::from_millis(2) < self.next {
            std::thread::sleep(Duration::from_millis(1));
        }
        while Instant::now() < self.next {
            std::hint::spin_loop();
        }
        self.next += self.every;
        for word in words {
            self.host.say(word);
        }
        if !self.free && self.host.picture().frames_wanted() {
            self.host.say(&Word::Frame);
        }
        let Some(peek) = self.host.picture().peek() else {
            return false;
        };
        if self.held.is_some_and(|held| held.sequence == peek.sequence) {
            return false;
        }
        let pitch = (peek.width as usize * 4).next_multiple_of(256);
        let began = Instant::now();
        self.memory.resize(pitch * peek.height as usize, 0);
        let read = self
            .host
            .picture()
            .read_rows(peek, &mut self.memory, pitch)
            .is_some();
        self.taking.add(began.elapsed().as_secs_f64() * 1000.0);
        if read {
            self.held = Some(peek);
            self.taken += 1;
        }
        read
    }

    fn run(&mut self, doing: Doing, time: Duration) -> [Measure; 3] {
        let (mut age, mut uneven, mut input) = <(Measure, Measure, Measure)>::default();
        let end = Instant::now() + time;
        let (mut content, mut frames, mut said) = (None::<f64>, 0u32, None::<(Instant, u32)>);
        let mut notched = Instant::now();
        let mut before = self.number(SCROLLED_AT);
        while Instant::now() < end {
            frames += 1;
            let mut words = Vec::new();
            match doing {
                Doing::Points => {
                    let x = 100 + frames * 7 % 1000;
                    words.push(Word::Move(x as f32, 700.0));
                    said.get_or_insert((self.next, x));
                }
                Doing::Browses if notched.elapsed() >= NOTCH_EVERY / 4 => {
                    notched = Instant::now();
                    let down = frames / 500 % 2 == 0;
                    words.push(Word::Wheel(if down { -NOTCH_PIXELS } else { NOTCH_PIXELS }));
                }
                Doing::Scrolls if notched.elapsed() >= NOTCH_EVERY => {
                    notched = Instant::now();
                    let down = frames / 1000 % 2 == 0;
                    words.push(Word::Wheel(if down { -NOTCH_PIXELS } else { NOTCH_PIXELS }));
                    said = Some((self.next, 0));
                }
                _ => {}
            }
            self.present(&words);
            match doing {
                Doing::Slides => {
                    let made = f64::from(self.number(TIME_AT));
                    age.add(clock() - made);
                    if let Some(last) = content.replace(made) {
                        let step = made - last;
                        uneven.add((step - self.every.as_secs_f64() * 1000.0).abs());
                    }
                }
                Doing::Points => {
                    if let Some((at, x)) = said
                        && self.number(POINTER_AT) >= x
                    {
                        input.add(at.elapsed().as_secs_f64() * 1000.0);
                        said = None;
                    }
                }
                Doing::Scrolls => {
                    let now = self.number(SCROLLED_AT);
                    if now != before
                        && let Some((at, _)) = said.take()
                    {
                        input.add(at.elapsed().as_secs_f64() * 1000.0);
                    }
                    if now != before {
                        // How far one presented frame moves it.
                        uneven.add(f64::from(now.abs_diff(before)));
                    }
                    before = now;
                }
                Doing::Nothing | Doing::Browses => {}
            }
        }
        [age, uneven, input]
    }
}

/// The processor time every `romevi-nui.exe` of this program's path used, in seconds.
fn processor(program: &str) -> f64 {
    let ask = format!(
        "(Get-Process romevi-nui -ErrorAction SilentlyContinue | Where-Object Path -eq '{}' | \
         ForEach-Object {{ $_.TotalProcessorTime.TotalSeconds }} | Measure-Object -Sum).Sum",
        Path::new(program).display()
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", &ask])
        .output();
    let said = output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    said.ok().and_then(|said| said.parse().ok()).unwrap_or(0.0)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [program, kind, rest @ ..] = args.as_slice() else {
        eprintln!(
            "usage: pace <romevi-nui.exe> (overlay|pages) [<presented a second>]... [--free]"
        );
        std::process::exit(2);
    };
    let free = rest.iter().any(|option| option == "--free");
    let mut rates: Vec<u32> = rest.iter().filter_map(|rate| rate.parse().ok()).collect();
    let busy = rest.iter().position(|option| option == "--busy");
    if let Some(threads) = busy.and_then(|at| rest.get(at + 1)?.parse().ok()) {
        rates.pop_if(|rate| *rate == threads);
        keep_busy(threads);
    }
    if rates.is_empty() {
        rates = RATES.to_vec();
    }
    if rest.iter().any(|option| option == "--card") {
        keep_card_busy();
    }
    let host = match kind.as_str() {
        "overlay" => overlay(program),
        _ => pages(program),
    };
    let mut game = Game {
        host,
        free,
        every: Duration::from_millis(16),
        next: Instant::now(),
        memory: vec![0; (SIZE.0 as usize * 4).next_multiple_of(256) * SIZE.1 as usize],
        held: None,
        taking: Measure::default(),
        taken: 0,
    };
    // Its page loads, and the pointer goes to the list.
    std::thread::sleep(Duration::from_secs(5));
    for rate in rates {
        for doing in DOINGS {
            game.every = Duration::from_secs(1) / rate;
            game.next = Instant::now();
            game.present(&[Word::Move(ON_LIST.0, ON_LIST.1)]);
            if doing == Doing::Slides {
                game.present(&[Word::Key(ANIMATE, true), Word::Key(ANIMATE, false)]);
            }
            if doing == Doing::Browses {
                game.present(&[Word::Key(LONG, true), Word::Key(LONG, false)]);
            }
            game.run(doing, SETTLES);
            let used = processor(program);
            let asked = Instant::now();
            game.next = Instant::now();
            game.run(doing, Duration::from_millis(100));
            (game.taken, game.taking) = (0, Measure::default());
            let began = Instant::now();
            let [age, uneven, input] = game.run(doing, MEASURED);
            let seconds = began.elapsed().as_secs_f64();
            let used = processor(program) - used;
            let whole = asked.elapsed();
            println!(
                "{kind} {rate:>3}/s {doing:?}: pictures {:.0}/s, repeated {:.0}%, age {} ms, \
                 uneven {:.1}, input {} ms, taking {} ms, host about {:.0}%",
                f64::from(game.taken) / seconds,
                100.0 * (1.0 - f64::from(game.taken) / (seconds * f64::from(rate))),
                age.said(),
                uneven.average(),
                input.said(),
                game.taking.said(),
                100.0 * used / whole.as_secs_f64(),
            );
            let _ = std::io::stdout().flush();
            if doing == Doing::Slides {
                game.next = Instant::now();
                game.present(&[Word::Key(ANIMATE, true), Word::Key(ANIMATE, false)]);
            }
        }
    }
}
