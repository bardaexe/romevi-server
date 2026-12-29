// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What pages drawn into the world (views, `ToHost::View`) cost on this PC: this program starts
//! `romevi-nui.exe` as the game does, gives it a resource with three pages for the world (a
//! still one, a CSS animation and an H.264 video), opens views of them and counts the pictures
//! each view makes, the host's processor time and its memory.
//!
//! ```text
//! cargo run -p romevi-nui --example views -- <romevi-nui.exe> <video.mp4> [--seconds 8]
//!     [--only video.html]
//! ```
//!
//! `--only` runs one round: one view of that page at 1280 x 720.
//!
//! The rounds: one view of each page at 512 x 256 and at 1280 x 720; 1, 4 and 8 views of the
//! animation at 1280 x 720 (the host's memory); the animation's rate while another view plays
//! the video; the animation and the video while nobody sees them. `ROMEVI_NUI_STATS=1` is set for the host, so it also says where each view's
//! pictures' time goes (its own lines, printed as they come).
use romevi_nui::{
    ipc::{self, FromHost, ToHost},
    launch::{self, Limits, Options, Priority},
    shm::Shared,
};
use romevi_session::nui::UiIndex;
use std::{
    collections::BTreeMap,
    io::BufReader,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

/// The resource the probe's pages belong to.
const RESOURCE: &str = "probe";
/// How long a round waits for its pages to load before it counts.
const WARM_UP: Duration = Duration::from_secs(4);
/// The screen's size the host starts at (it shows no page over the screen).
const SCREEN: (u32, u32) = (1280, 720);

const STILL: &str = r#"<!doctype html><html><body style="margin:0;background:#20242c;color:#eee;
font:48px sans-serif;display:flex;align-items:center;justify-content:center;height:100vh">
<div>A still page<br><small>nothing moves</small></div></body></html>"#;

const ANIMATION: &str = r#"<!doctype html><html><head><style>
html,body{margin:0;height:100%;overflow:hidden;background:#111}
.box{position:absolute;top:30%;left:10%;width:30vh;height:30vh;background:#ff5a3c;
animation:spin 2s linear infinite, slide 3s ease-in-out infinite alternate}
.bar{position:absolute;bottom:0;height:10%;width:100%;
background:linear-gradient(90deg,#08f,#0f8,#f80,#08f);background-size:300% 100%;
animation:flow 2s linear infinite}
@keyframes spin{to{transform:rotate(360deg)}}
@keyframes slide{to{left:70%}}
@keyframes flow{to{background-position:300% 0}}
</style></head><body><div class="box"></div><div class="bar"></div></body></html>"#;

const VIDEO: &str = r#"<!doctype html><html><body style="margin:0;background:#000;overflow:hidden">
<video src="video.mp4" autoplay muted loop style="width:100vw;height:100vh;object-fit:cover">
</video></body></html>"#;

/// One view of a round: its page and size.
#[derive(Clone, Copy)]
struct Asked {
    /// Nobody can see it ([`Shared::set_unseen`]).
    unseen: bool,
    page: &'static str,
    size: (u32, u32),
}

/// What a round measured for one view.
struct Counted {
    page: &'static str,
    size: (u32, u32),
    pictures: u64,
}

/// What a round measured.
struct Round {
    views: Vec<Counted>,
    seconds: f64,
    /// Processor time of the host while counting, in milliseconds.
    processor_ms: f64,
    /// The host's private memory and working set at the end, in MiB.
    memory: Option<(f64, f64)>,
}

fn files(video: &Path) -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([
        ("still.html".to_owned(), STILL.as_bytes().to_vec()),
        ("animation.html".to_owned(), ANIMATION.as_bytes().to_vec()),
        ("video.html".to_owned(), VIDEO.as_bytes().to_vec()),
        (
            "video.mp4".to_owned(),
            std::fs::read(video).expect("the video cannot be read"),
        ),
    ])
}

/// The host's processor time so far, in milliseconds.
fn processor_ms(id: u32) -> f64 {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    /// FILETIME counts 100 ns.
    const TICKS_PER_MS: f64 = 10_000.0;
    // SAFETY: a handle of our own child, closed below; out pointers are ours.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else {
            return 0.0;
        };
        let (mut created, mut ended, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let ok = GetProcessTimes(process, &mut created, &mut ended, &mut kernel, &mut user);
        let _ = CloseHandle(process);
        if ok.is_err() {
            return 0.0;
        }
        let ticks =
            |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        (ticks(kernel) + ticks(user)) as f64 / TICKS_PER_MS
    }
}

/// The host's private memory and working set, in MiB, as Windows counts them.
fn memory(id: u32) -> Option<(f64, f64)> {
    let script =
        format!("$p = Get-Process -Id {id}; \"$($p.PrivateMemorySize64) $($p.WorkingSet64)\"");
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut numbers = text.split_whitespace().map(|n| n.parse::<f64>().ok());
    let mib = 1024.0 * 1024.0;
    Some((numbers.next()?? / mib, numbers.next()?? / mib))
}

/// Answer the host's file reads, and print what it says.
fn serve(
    hearing: &mpsc::Receiver<FromHost>,
    output: &mut std::fs::File,
    files: &BTreeMap<String, Vec<u8>>,
) {
    while let Ok(message) = hearing.try_recv() {
        match message {
            FromHost::Read { id, path, .. } => {
                let bytes = files.get(&path);
                ipc::write(
                    output,
                    &ToHost::File {
                        id,
                        size: bytes.map(|bytes| bytes.len() as u64),
                    },
                )
                .unwrap();
                if let Some(bytes) = bytes {
                    ipc::write_bytes(output, bytes).unwrap();
                }
            }
            FromHost::Log { text } => println!("    host: {text}"),
            FromHost::Hung { resource, view } => println!("    hung: {resource} {view:?}"),
            _ => {}
        }
    }
}

/// One round: a host with `asked` views, counted for `seconds` after the warm-up.
fn round(
    program: &Path,
    files: &BTreeMap<String, Vec<u8>>,
    asked: &[Asked],
    seconds: u64,
) -> Round {
    let screen = Shared::create().unwrap();
    let options = Options {
        network: false,
        width: SCREEN.0,
        height: SCREEN.1,
        limits: Limits::default(),
        strict_handles: true,
        priority: Priority::AboveNormal,
    };
    let host = launch::start(program, &screen, &options).expect("the host did not start");
    let mut input = BufReader::new(host.from_host.try_clone().unwrap());
    let mut output = host.to_host.try_clone().unwrap();
    let (heard, hearing) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(Some(message)) = ipc::read::<FromHost>(&mut input) {
            if heard.send(message).is_err() {
                break;
            }
        }
    });
    let pages: Vec<String> = ["still.html", "animation.html", "video.html"]
        .map(str::to_owned)
        .to_vec();
    let index = UiIndex::build_pages(None, &pages, files).unwrap();
    ipc::write(
        &mut output,
        &ToHost::Page {
            resource: RESOURCE.into(),
            version: "v1".into(),
            server: "sprobe".into(),
            index: serde_json::to_value(&index).unwrap(),
        },
    )
    .unwrap();
    let mut memories = Vec::new();
    for (number, view) in asked.iter().enumerate() {
        let memory = Shared::create_sized(view.size.0, view.size.1).unwrap();
        memory.set_unseen(view.unseen);
        let frame = host.hand(memory.handle()).unwrap();
        ipc::write(
            &mut output,
            &ToHost::View {
                view: number as u32 + 1,
                resource: RESOURCE.into(),
                page: view.page.into(),
                width: view.size.0,
                height: view.size.1,
                transparent: false,
                fps: 60,
                frame,
                turned: false,
            },
        )
        .unwrap();
        memories.push(memory);
    }
    let warm = Instant::now() + WARM_UP;
    while Instant::now() < warm {
        serve(&hearing, &mut output, files);
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut last: Vec<u64> = memories
        .iter()
        .map(|m| m.peek().map_or(0, |p| p.sequence))
        .collect();
    let mut pictures = vec![0u64; memories.len()];
    let processor_before = processor_ms(host.id);
    let started = Instant::now();
    let end = started + Duration::from_secs(seconds);
    while Instant::now() < end {
        serve(&hearing, &mut output, files);
        for (number, memory) in memories.iter().enumerate() {
            if let Some(peek) = memory.peek()
                && peek.sequence != last[number]
            {
                last[number] = peek.sequence;
                pictures[number] += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let elapsed = started.elapsed().as_secs_f64();
    let processor = processor_ms(host.id) - processor_before;
    let memory = memory(host.id);
    let _ = ipc::write(&mut output, &ToHost::Quit);
    host.wait(Duration::from_secs(3));
    Round {
        views: asked
            .iter()
            .zip(pictures)
            .map(|(view, pictures)| Counted {
                page: view.page,
                size: view.size,
                pictures,
            })
            .collect(),
        seconds: elapsed,
        processor_ms: processor,
        memory,
    }
}

fn show(title: &str, round: &Round) {
    let (private, working) = round.memory.unwrap_or_default();
    println!(
        "{title}: host processor {:.0} ms a second, memory {private:.0} MiB private, {working:.0} \
         MiB working set",
        round.processor_ms / round.seconds
    );
    for view in &round.views {
        println!(
            "    {} {}x{}: {:.1} pictures a second",
            view.page,
            view.size.0,
            view.size.1,
            view.pictures as f64 / round.seconds
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [program, video, options @ ..] = args.as_slice() else {
        eprintln!("usage: views <romevi-nui.exe> <video.mp4> [--seconds 8] [--only <page>]");
        std::process::exit(2);
    };
    let mut seconds = 8u64;
    let mut only = None;
    let mut options = options.iter();
    while let Some(option) = options.next() {
        match option.as_str() {
            "--seconds" => {
                seconds = options
                    .next()
                    .and_then(|value| value.parse().ok())
                    .expect("--seconds takes a number")
            }
            "--only" => only = options.next().cloned(),
            other => panic!("unknown option {other}"),
        }
    }
    // SAFETY: set before any thread of this program reads the environment; the host inherits it.
    unsafe { std::env::set_var("ROMEVI_NUI_STATS", "1") };
    let program = Path::new(program);
    let files = files(Path::new(video));
    let small = (512, 256);
    let large = (1280, 720);
    if let Some(page) = only {
        let page: &'static str = page.leak();
        let measured = round(
            program,
            &files,
            &[Asked {
                page,
                size: large,
                unseen: false,
            }],
            seconds,
        );
        show(&format!("one view, {page} 1280x720"), &measured);
        return;
    }
    let baseline = round(program, &files, &[], seconds);
    show("no view", &baseline);
    for size in [small, large] {
        for page in ["still.html", "animation.html", "video.html"] {
            let measured = round(
                program,
                &files,
                &[Asked {
                    page,
                    size,
                    unseen: false,
                }],
                seconds,
            );
            show(
                &format!("one view, {page} {}x{}", size.0, size.1),
                &measured,
            );
        }
    }
    for count in [1usize, 4, 8] {
        let asked = vec![
            Asked {
                page: "animation.html",
                size: large,
                unseen: false,
            };
            count
        ];
        let measured = round(program, &files, &asked, seconds);
        show(
            &format!("{count} views of the animation 1280x720"),
            &measured,
        );
    }
    for page in ["animation.html", "video.html"] {
        let asked = Asked {
            page,
            size: large,
            unseen: true,
        };
        let measured = round(program, &files, &[asked], seconds);
        show(&format!("{page} 1280x720 that nobody sees"), &measured);
    }
    let beside = [
        Asked {
            page: "animation.html",
            size: large,
            unseen: false,
        },
        Asked {
            page: "video.html",
            size: large,
            unseen: false,
        },
    ];
    let measured = round(program, &files, &beside, seconds);
    show("the animation beside a video", &measured);
}
