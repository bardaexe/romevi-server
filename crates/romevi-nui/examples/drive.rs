//! Drive `romevi-nui.exe` without the game: show a page from a folder, say what a server would
//! say to it, click it, answer its callbacks and save the picture the game would be given.
//!
//! ```text
//! cargo run -p romevi-nui --example drive -- <romevi-nui.exe> <resource folder> <page> <out.png>
//!     [--name hud] [--size 1920x1080] [--wait 5] [--message '{"action":"open"}']...
//!     [--focus] [--click 640,360] [--type hello] [--audio 0.5,false] [--pause 2]
//!     [--sessions] [--unload]
//! ```
//!
//! Callbacks the page makes are printed and answered `{"ok":true}`. `--audio` sets the pages'
//! sound level, `--pause` waits that many seconds before the next step, `--sessions` prints the
//! host's Windows audio sessions (state, volume, mute) and `--unload` takes the page away.
use romevi_nui::{
    ipc::{self, FromHost, ToHost},
    shm::Shared,
};
use romevi_session::resource::{hash, ui::UiIndex};
use std::{
    collections::BTreeMap,
    io::{BufReader, Write},
    net::{Ipv4Addr, TcpListener},
    path::Path,
    time::{Duration, Instant},
};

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
            "--message" => steps.push(Step::Say(ToHost::Message {
                resource: String::new(),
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

    // The player's cache, as the game fills it: every file under its hash.
    let cache = std::env::temp_dir().join(format!("romevi-nui-drive-{}", std::process::id()));
    std::fs::create_dir_all(&cache).unwrap();
    let mut files = BTreeMap::new();
    walk(Path::new(folder), "", &mut files);
    for bytes in files.values() {
        std::fs::write(cache.join(hash(bytes)), bytes).unwrap();
    }
    let index = UiIndex::build(page, &files).expect("the page is not among the folder's files");
    println!("{} files, {} bytes", index.files.len(), index.size());

    let frame = format!("romevi-nui-drive-{}", std::process::id());
    let picture = Shared::create(&frame).unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let started = Instant::now();
    let mut child = std::process::Command::new(host)
        .args(["--control", &listener.local_addr().unwrap().to_string()])
        .args(["--token", "drive", "--frame", &frame])
        .args([
            "--width",
            &size.0.to_string(),
            "--height",
            &size.1.to_string(),
        ])
        .spawn()
        .expect("the host did not start");
    let (stream, _) = listener.accept().unwrap();
    let mut input = BufReader::new(stream.try_clone().unwrap());
    let mut output = stream;
    assert_eq!(
        ipc::read::<FromHost>(&mut input).unwrap(),
        Some(FromHost::Hello {
            token: "drive".into()
        })
    );
    println!("host up after {:?}", started.elapsed());
    let (heard, hearing) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(Some(message)) = ipc::read::<FromHost>(&mut input) {
            if heard.send(message).is_err() {
                break;
            }
        }
    });
    let mut say = |message: ToHost| ipc::write(&mut output, &message).unwrap();
    say(ToHost::Page {
        resource: name.clone(),
        version: "v1".into(),
        root: cache.to_string_lossy().into_owned(),
        index: serde_json::to_value(&index).unwrap(),
    });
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
    let mut last = 0;
    while Instant::now() < end {
        while let Ok(message) = hearing.try_recv() {
            println!("host: {}", serde_json::to_string(&message).unwrap());
            if let FromHost::Callback { id, .. } = message {
                say(ToHost::Reply {
                    id,
                    status: 200,
                    body: serde_json::json!({"ok": true}),
                });
            }
        }
        if Instant::now() >= next {
            let mut pause = Duration::from_millis(150);
            match steps.next() {
                Some(Step::Say(message)) => say(message),
                Some(Step::Pause(time)) => pause = time,
                Some(Step::Sessions) => {
                    println!("sessions: {:?}", sessions(child.id()));
                }
                None => {}
            }
            next = Instant::now() + pause;
        }
        if let Some(peek) = picture.peek()
            && peek.sequence != last
        {
            last = peek.sequence;
            pictures += 1;
        }
        std::thread::sleep(Duration::from_millis(5));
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
            println!(
                "picture {}x{} visible={} transparent={clear} opaque={solid} pictures={pictures}",
                read.width, read.height, read.visible
            );
        }
        None => println!("no picture"),
    }
    say(ToHost::Quit);
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&cache);
}
