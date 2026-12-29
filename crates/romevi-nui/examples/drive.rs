// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Drive `romevi-nui.exe` without the game: start it as the game does (locked down,
//! [`romevi_nui::launch`]), show a page from a folder, say what a server would say to it, click
//! it, answer its callbacks and its file reads, and save the picture the game would be given.
//!
//! ```text
//! cargo run -p romevi-nui --example drive -- <romevi-nui.exe> <resource folder> <page> <out.png>
//!     [--name hud] [--size 1920x1080] [--wait 5] [--site https://cdn.example.com]...
//!     [--message '{"action":"open"}']... [--focus] [--click 640,360] [--type hello]
//!     [--audio 0.5,false] [--pause 2] [--sessions] [--unload] [--processors 2]
//!     [--early '{"action":"open"}']... [--load 8] [--load-priority highest] [--priority normal]
//!     [--latency 20]
//! ```
//!
//! Callbacks the page makes are printed and answered `{"ok":true}`. `--site` lets the page
//! reach a site (as `ui_sites` does), `--audio` sets the pages' sound level, `--pause` waits
//! that many seconds before the next step, `--sessions` prints the host's Windows audio
//! sessions (state, volume, mute) and `--unload` takes the page away. `--processors` is the
//! host's share of the processors (the game's default otherwise). `--early` sends a message
//! right after the page, before it has loaded (the others go once it has had time to). The
//! pictures the host made a second, and the longest wait between two, are printed at the end.
//!
//! `--load <n>` keeps n threads of this program busy from before the start to the end, above
//! normal priority (as the game raises its own; `--load-priority highest`: as the threads of an
//! above-normal process, the host's own level), to see how the host fares beside a game that
//! fills the processor. `--priority normal` starts the host at normal priority
//! instead of above normal (the game's way), for comparison. At the end the example says when
//! the host first spoke and first finished a turn of its loop, the longest gap between two of
//! its "alive" words, and the longest its loop went without a turn (as the host said it).
//!
//! `--latency <n>`, after the wait: n times, the left button is pressed and let go at a point
//! of the page (half its width, two thirds of its height), and the time is taken from the press
//! until a new picture whose pixel at that point differs from before; the median and the longest
//! are printed. The "work" page (`examples/pages/work/`) flips its colour there on every press.
//! A picture is copied to look at its pixel, which adds a few milliseconds to each.
use romevi_nui::{
    ipc::{self, FromHost, ToHost},
    launch::{self, Limits, Options, Priority},
    shm::Shared,
};
use romevi_session::nui::UiIndex;
use std::{
    collections::BTreeMap,
    io::{BufReader, Write},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::System::Threading::{
    THREAD_PRIORITY, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_HIGHEST,
};

/// `count` threads that keep a processor each busy until `stop`, at `priority` (a thread
/// priority of this normal-priority process: above normal is base 9, as the game's own raised
/// threads; highest is base 10, as the threads of an above-normal process and the host's).
fn load(count: usize, priority: THREAD_PRIORITY, stop: &Arc<AtomicBool>) {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
    for _ in 0..count {
        let stop = Arc::clone(stop);
        std::thread::spawn(move || {
            // SAFETY: this thread's own pseudo-handle.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), priority) };
            let mut spun = 0u64;
            while !stop.load(Ordering::Relaxed) {
                spun = std::hint::black_box(spun.wrapping_add(1));
            }
        });
    }
}

fn walk(folder: &Path, relative: &str, files: &mut BTreeMap<String, Vec<u8>>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if relative.is_empty() {
            name
        } else {
            format!("{relative}/{name}")
        };
        if entry.path().is_dir() {
            walk(&entry.path(), &path, files);
        } else if let Ok(bytes) = std::fs::read(entry.path()) {
            files.insert(path, bytes);
        }
    }
}

/// A PNG of `bgra` (premultiplied), stored without compression.
fn png(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    fn crc(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & (!(crc & 1)).wrapping_add(1));
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc(&body).to_be_bytes());
    }
    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    for row in bgra.chunks_exact(width as usize * 4) {
        raw.push(0);
        for pixel in row.as_chunks::<4>().0 {
            let alpha = u32::from(pixel[3]);
            let straight = |c: u8| {
                (u32::from(c) * 255)
                    .checked_div(alpha)
                    .map_or(0, |value| value.min(255) as u8)
            };
            raw.extend_from_slice(&[
                straight(pixel[2]),
                straight(pixel[1]),
                straight(pixel[0]),
                pixel[3],
            ]);
        }
    }
    let mut zlib = vec![0x78, 0x01];
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    let mut blocks = raw.chunks(65535).peekable();
    while let Some(block) = blocks.next() {
        zlib.push(u8::from(blocks.peek().is_none()));
        zlib.extend_from_slice(&(block.len() as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// How long `--latency` waits for a changed picture before it counts a press as lost.
const LATENCY_TIMEOUT: Duration = Duration::from_secs(2);
/// How long `--latency` lets the page settle between two presses.
const LATENCY_SETTLE: Duration = Duration::from_millis(150);

/// The colour of the pixel at `(x, y)` of the newest picture, its sequence, if it can be read.
fn pixel(picture: &Shared, buffer: &mut [u8], (x, y): (u32, u32)) -> Option<([u8; 4], u64)> {
    let read = picture.read(buffer)?;
    let at = (y.min(read.height - 1) as usize * read.width as usize
        + x.min(read.width - 1) as usize)
        * 4;
    Some((buffer.get(at..at + 4)?.try_into().ok()?, read.sequence))
}

/// `--latency`: `count` presses at `point`, each timed until a picture changed there. Callbacks
/// the page makes meanwhile are answered; its other words are left.
fn latency(
    picture: &Shared,
    output: &mut std::fs::File,
    hearing: &std::sync::mpsc::Receiver<(Instant, FromHost)>,
    count: usize,
    point: (u32, u32),
) -> (Vec<Duration>, usize) {
    let mut buffer = vec![0u8; 3840 * 2160 * 4];
    let say = |output: &mut std::fs::File, message: ToHost| ipc::write(output, &message).unwrap();
    let answer = |output: &mut std::fs::File| {
        while let Ok((_, message)) = hearing.try_recv() {
            if let FromHost::Callback { id, .. } = message {
                say(
                    output,
                    ToHost::Reply {
                        id,
                        status: 200,
                        body: serde_json::json!({"ok": true}),
                    },
                );
            }
        }
    };
    say(
        output,
        ToHost::MouseMove {
            x: point.0 as f32,
            y: point.1 as f32,
        },
    );
    let (mut times, mut lost) = (Vec::new(), 0);
    for _ in 0..count {
        std::thread::sleep(LATENCY_SETTLE);
        answer(output);
        let Some((before, mut last)) = pixel(picture, &mut buffer, point) else {
            lost += 1;
            continue;
        };
        let pressed = Instant::now();
        say(
            output,
            ToHost::MouseButton {
                button: 0,
                down: true,
            },
        );
        let changed = loop {
            if pressed.elapsed() > LATENCY_TIMEOUT {
                break None;
            }
            answer(output);
            if let Some(peek) = picture.peek()
                && peek.sequence != last
                && let Some((now, sequence)) = pixel(picture, &mut buffer, point)
            {
                last = sequence;
                if now != before {
                    break Some(pressed.elapsed());
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        say(
            output,
            ToHost::MouseButton {
                button: 0,
                down: false,
            },
        );
        match changed {
            Some(time) => times.push(time),
            None => lost += 1,
        }
    }
    times.sort();
    (times, lost)
}

/// What the example does, in order.
enum Step {
    Say(ToHost),
    Pause(Duration),
    Sessions,
}

/// The audio sessions of process `pid` on the default output: state, volume, mute.
fn sessions(pid: u32) -> Vec<String> {
    use windows::Win32::Media::Audio::{
        IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
        MMDeviceEnumerator, eConsole, eRender,
    };
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
    use windows::core::Interface;
    let _com = romevi_nui::audio::Com::new();
    let mut found = Vec::new();
    // SAFETY: COM is initialised on this thread; every object is used within the block.
    unsafe {
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return found;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return found;
        };
        let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return found;
        };
        let Ok(list) = manager.GetSessionEnumerator() else {
            return found;
        };
        for index in 0..list.GetCount().unwrap_or(0) {
            let Ok(control) = list
                .GetSession(index)
                .and_then(|c| c.cast::<IAudioSessionControl2>())
            else {
                continue;
            };
            if control.GetProcessId().ok() != Some(pid) {
                continue;
            }
            let state = control.GetState().map(|s| s.0).unwrap_or(-1);
            let state = ["inactive", "active", "expired"]
                .get(state as usize)
                .copied()
                .unwrap_or("unknown");
            let peak = control
                .cast::<windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation>()
                .and_then(|meter| meter.GetPeakValue())
                .unwrap_or(-1.0);
            let (volume, muted) = control
                .cast::<ISimpleAudioVolume>()
                .map(|v| {
                    (
                        v.GetMasterVolume().unwrap_or(-1.0),
                        v.GetMute().map(|m| m.as_bool()).unwrap_or(false),
                    )
                })
                .unwrap_or((-1.0, false));
            found.push(format!(
                "{state} volume={volume:.2} muted={muted} peak={peak:.3}"
            ));
        }
    }
    found
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [host, folder, page, out, options @ ..] = args.as_slice() else {
        eprintln!("usage: drive <romevi-nui.exe> <resource folder> <page> <out.png> [options]");
        std::process::exit(2);
    };
    let (mut name, mut size, mut wait) = ("demo".to_owned(), (1920u32, 1080u32), 5u64);
    let mut sites = Vec::new();
    let mut limits = Limits::default();
    let mut early = Vec::new();
    let (mut busy, mut priority) = (0usize, Priority::AboveNormal);
    let mut busy_priority = THREAD_PRIORITY_ABOVE_NORMAL;
    let mut presses = 0usize;
    // What happens, in the order given, a moment apart.
    let mut steps: Vec<Step> = Vec::new();
    let mut options = options.iter();
    while let Some(option) = options.next() {
        let mut value = || options.next().cloned().unwrap_or_default();
        match option.as_str() {
            "--name" => name = value(),
            "--size" => {
                let value = value();
                let (w, h) = value.split_once('x').unwrap_or(("1920", "1080"));
                size = (w.parse().unwrap_or(1920), h.parse().unwrap_or(1080));
            }
            "--wait" => wait = value().parse().unwrap_or(5),
            "--early" => early.push(
                serde_json::from_str::<serde_json::Value>(&value()).expect("--early takes JSON"),
            ),
            "--processors" => {
                limits.processors = value().parse().expect("--processors takes a number");
            }
            "--site" => sites.push(value()),
            "--load" => busy = value().parse().expect("--load takes a number of threads"),
            "--latency" => {
                presses = value()
                    .parse()
                    .expect("--latency takes a number of presses")
            }
            "--load-priority" => {
                busy_priority = match value().as_str() {
                    "above" => THREAD_PRIORITY_ABOVE_NORMAL,
                    "highest" => THREAD_PRIORITY_HIGHEST,
                    other => panic!("--load-priority takes above or highest, not {other}"),
                }
            }
            "--priority" => {
                priority = match value().as_str() {
                    "normal" => Priority::Normal,
                    "above" | "above-normal" => Priority::AboveNormal,
                    other => panic!("--priority takes normal or above, not {other}"),
                }
            }
            "--message" => steps.push(Step::Say(ToHost::Message {
                resource: String::new(),
                view: None,
                data: serde_json::from_str(&value()).expect("--message takes JSON"),
            })),
            "--focus" => steps.push(Step::Say(ToHost::Focus {
                resource: String::new(),
                focus: true,
                cursor: true,
            })),
            "--audio" => {
                let value = value();
                let (volume, muted) = value.split_once(',').expect("--audio takes volume,muted");
                steps.push(Step::Say(ToHost::Audio {
                    volume: volume.parse().expect("a volume from 0 to 1"),
                    muted: muted == "true",
                }));
            }
            "--pause" => steps.push(Step::Pause(Duration::from_secs_f64(
                value().parse().expect("--pause takes seconds"),
            ))),
            "--sessions" => steps.push(Step::Sessions),
            "--unload" => steps.push(Step::Say(ToHost::Unload {
                resource: String::new(),
            })),
            "--click" => {
                let value = value();
                let (x, y) = value.split_once(',').expect("--click takes x,y");
                steps.push(Step::Say(ToHost::MouseMove {
                    x: x.parse().unwrap(),
                    y: y.parse().unwrap(),
                }));
                for down in [true, false] {
                    steps.push(Step::Say(ToHost::MouseButton { button: 0, down }));
                }
            }
            "--type" => {
                for c in value().chars() {
                    for down in [true, false] {
                        steps.push(Step::Say(ToHost::Key {
                            key: u32::from(c.to_ascii_uppercase()),
                            down,
                            text: Some(c.to_string()),
                        }));
                    }
                }
            }
            other => panic!("unknown option {other}"),
        }
    }

    let mut files = BTreeMap::new();
    walk(Path::new(folder), "", &mut files);
    let mut index = UiIndex::build(page, &files).expect("the page is not among the folder's files");
    index.sites = sites;
    println!("{} files, {} bytes", index.files.len(), index.size());

    let picture = Shared::create().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    if busy > 0 {
        load(busy, busy_priority, &stop);
        // This thread starts the host, answers it and takes its pictures as the game would: above
        // the busy threads (it sleeps between its looks), or it would be starved itself.
        // SAFETY: this thread's own pseudo-handle.
        let _ = unsafe {
            windows::Win32::System::Threading::SetThreadPriority(
                windows::Win32::System::Threading::GetCurrentThread(),
                windows::Win32::System::Threading::THREAD_PRIORITY_TIME_CRITICAL,
            )
        };
        println!("{busy} busy threads");
    }
    let started = Instant::now();
    let options = Options {
        network: !index.sites.is_empty(),
        width: size.0,
        height: size.1,
        limits,
        strict_handles: true,
        priority,
    };
    let child = launch::start(Path::new(host), &picture, &options).expect("the host did not start");
    println!(
        "host {} started, {:?}, priority {:?}",
        child.id, child.isolation, child.priority
    );
    let mut input = BufReader::new(child.from_host.try_clone().unwrap());
    let mut output = child.to_host.try_clone().unwrap();
    let (heard, hearing) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        };
        // When a word came is noted as it comes, busy threads or not (this thread waits on the
        // pipe the rest of the time).
        // SAFETY: this thread's own pseudo-handle.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        while let Ok(Some(message)) = ipc::read::<FromHost>(&mut input) {
            if heard.send((Instant::now(), message)).is_err() {
                break;
            }
        }
    });
    let say = |output: &mut std::fs::File, message: ToHost| ipc::write(output, &message).unwrap();
    say(
        &mut output,
        ToHost::Page {
            resource: name.clone(),
            version: "v1".into(),
            server: "sdrive".into(),
            index: serde_json::to_value(&index).unwrap(),
        },
    );
    for data in early {
        say(
            &mut output,
            ToHost::Message {
                resource: name.clone(),
                data,
                view: None,
            },
        );
    }
    // The options were read before the name was known.
    for step in &mut steps {
        if let Step::Say(
            ToHost::Message { resource, .. }
            | ToHost::Focus { resource, .. }
            | ToHost::Unload { resource },
        ) = step
        {
            resource.clone_from(&name);
        }
    }
    let begin = Instant::now() + Duration::from_secs(wait.min(3));
    let end = Instant::now() + Duration::from_secs(wait);
    let mut steps = steps.into_iter();
    let mut next = begin;
    let mut pictures = 0u64;
    // Counted from when the steps begin (the page has loaded by then).
    let mut counted: Option<Instant> = None;
    // The longest wait between two pictures, and how many waits were over 50 ms.
    let (mut seen, mut longest, mut long) = (None::<Instant>, Duration::ZERO, 0u32);
    // As the game takes them: 40 frames a second, each copying the picture if it is new, row by
    // row into memory laid out for the graphics card; a copy the host wrote over is lost.
    let (mut frame, mut shown, mut taken, mut torn) = (Instant::now(), 0u64, 0u64, 0u64);
    let mut upload = Vec::new();
    let mut last = 0;
    // The host's "alive" words: the first, the first after a turn of its loop, the last, the
    // longest gap between two, and the longest its loop went without a turn (and in which step).
    let (mut first_word, mut first_turn, mut last_word) = (None, None, None::<Instant>);
    let mut longest_gap = Duration::ZERO;
    let (mut longest_turn, mut longest_step) = (0u64, String::new());
    while Instant::now() < end {
        while let Ok((at, message)) = hearing.try_recv() {
            match message {
                FromHost::Alive {
                    turned_ms, phase, ..
                } => {
                    if first_word.is_none() {
                        first_word = Some(at - started);
                        println!("host's first word after {:?}", at - started);
                    }
                    // An older host says no step: its word is its loop's turn.
                    if first_turn.is_none() && phase != "start" {
                        first_turn = Some(at - started);
                        println!("host's first turn after {:?}", at - started);
                    }
                    if let Some(last) = last_word.replace(at) {
                        longest_gap = longest_gap.max(at - last);
                    }
                    if phase != "start" && turned_ms > longest_turn {
                        (longest_turn, longest_step) = (turned_ms, phase.clone());
                    }
                    if turned_ms > 3000 {
                        println!("host's loop: last turn {turned_ms} ms ago, in step {phase}");
                    }
                }
                FromHost::Read { id, resource, path } => {
                    // The game reads the page's own files, and nothing else.
                    let bytes = (resource == name)
                        .then(|| index.file(&path))
                        .flatten()
                        .and_then(|file| files.get(&file.path));
                    println!(
                        "host read {path}: {}",
                        bytes.map_or("none".into(), |b| format!("{} bytes", b.len()))
                    );
                    say(
                        &mut output,
                        ToHost::File {
                            id,
                            size: bytes.map(|bytes| bytes.len() as u64),
                        },
                    );
                    if let Some(bytes) = bytes {
                        ipc::write_bytes(&mut output, bytes).unwrap();
                    }
                }
                FromHost::Callback { id, .. } => {
                    println!("host: {}", serde_json::to_string(&message).unwrap());
                    say(
                        &mut output,
                        ToHost::Reply {
                            id,
                            status: 200,
                            body: serde_json::json!({"ok": true}),
                        },
                    );
                }
                other => println!("host: {}", serde_json::to_string(&other).unwrap()),
            }
        }
        if Instant::now() >= next {
            let mut pause = Duration::from_millis(150);
            match steps.next() {
                Some(Step::Say(message)) => say(&mut output, message),
                Some(Step::Pause(time)) => pause = time,
                Some(Step::Sessions) => {
                    println!("sessions: {:?}", sessions(child.id));
                }
                None => {}
            }
            next = Instant::now() + pause;
        }
        if let Some(peek) = picture.peek()
            && peek.sequence != last
        {
            last = peek.sequence;
            if Instant::now() >= begin {
                counted.get_or_insert_with(Instant::now);
                pictures += 1;
                if let Some(at) = seen.replace(Instant::now()) {
                    longest = longest.max(at.elapsed());
                    long += u32::from(at.elapsed() > Duration::from_millis(50));
                }
            }
        }
        if frame.elapsed() >= Duration::from_millis(25) {
            frame = Instant::now();
            if let Some(peek) = picture.peek()
                && peek.sequence != shown
                && Instant::now() >= begin
            {
                let pitch = (peek.width as usize * 4).next_multiple_of(256);
                upload.resize(pitch * peek.height as usize, 0);
                if picture.read_rows(peek, &mut upload, pitch).is_some() {
                    shown = peek.sequence;
                    taken += 1;
                } else {
                    torn += 1;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    // The rates are of the wait, not of the presses after it.
    let counted = counted.map(|at| at.elapsed());
    if presses > 0 {
        let point = (size.0 / 2, size.1 * 2 / 3);
        let (times, lost) = latency(&picture, &mut output, &hearing, presses, point);
        let median = times.get(times.len() / 2).copied().unwrap_or_default();
        println!(
            "latency: {} presses at {},{}: press to changed picture median {median:?}, longest \
             {:?}, {lost} without a change within {LATENCY_TIMEOUT:?}",
            times.len() + lost,
            point.0,
            point.1,
            times.last().copied().unwrap_or_default(),
        );
    }
    let mut buffer = vec![0u8; 3840 * 2160 * 4];
    let read = (0..50).find_map(|_| {
        std::thread::sleep(Duration::from_millis(10));
        picture.read(&mut buffer)
    });
    match read {
        Some(read) => {
            let length = read.width as usize * read.height as usize * 4;
            let (mut clear, mut solid) = (0u64, 0u64);
            for pixel in buffer[..length].as_chunks::<4>().0 {
                clear += u64::from(pixel[3] == 0);
                solid += u64::from(pixel[3] == 255);
            }
            std::fs::File::create(out)
                .unwrap()
                .write_all(&png(read.width, read.height, &buffer[..length]))
                .unwrap();
            let rate = counted.map_or(0.0, |time| pictures as f64 / time.as_secs_f64());
            println!(
                "picture {}x{} visible={} transparent={clear} opaque={solid} pictures={pictures} \
                 ({rate:.1} a second; longest wait {longest:?}, {long} over 50 ms); a game at 40 \
                 frames a second took {taken} ({:.1} a second), {torn} copies lost",
                read.width,
                read.height,
                read.visible,
                taken as f64 / counted.map_or(1.0, |time| time.as_secs_f64()),
            );
        }
        None => println!("no picture"),
    }
    println!(
        "alive: first word {first_word:?}, first turn {first_turn:?}, longest gap between words \
         {longest_gap:?}, longest without a turn {longest_turn} ms{}",
        if longest_step.is_empty() {
            String::new()
        } else {
            format!(" (in step {longest_step})")
        }
    );
    stop.store(true, Ordering::Relaxed);
    say(&mut output, ToHost::Quit);
    for _ in 0..50 {
        if child.ended().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
