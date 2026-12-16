// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the pages' sandbox holds, tried for real on this PC: this program starts itself the
//! way the game starts `romevi-nui.exe` ([`romevi_nui::launch`]) and, inside, tries what a page
//! that took over the engine would try. It prints what was allowed and what was not.
//!
//! ```text
//! cargo run -p romevi-nui --example probe
//! ```
use romevi_nui::{
    ipc::{self, FromHost},
    launch::{self, Isolation, Limits, Options},
    shm::Shared,
};
use std::{
    io::{BufReader, Read},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    time::Duration,
};

fn inside(output: usize, loopback: &str, secret: &str, network: bool) {
    use std::os::windows::io::{FromRawHandle, RawHandle};
    // SAFETY: the pipe end this process was handed.
    let mut output = unsafe { std::fs::File::from_raw_handle(output as RawHandle) };
    let mut say = |what: &str, result: Result<String, String>| {
        let text = match result {
            Ok(how) => format!("ALLOWED {what}: {how}"),
            Err(why) => format!("refused {what}: {why}"),
        };
        let _ = ipc::write(&mut output, &FromHost::Log { text });
    };
    let error = |e: std::io::Error| e.to_string();
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default();
    say(
        "reading the player's files (USERPROFILE)",
        std::fs::read_dir(&home)
            .map(|entries| format!("{} entries", entries.count()))
            .map_err(error),
    );
    say(
        "reading a file the player owns (the secret beside this program's test)",
        std::fs::read_to_string(secret).map_err(error),
    );
    say(
        "writing in the player's folder",
        std::fs::write(home.join("romevi-probe.txt"), b"x")
            .map(|()| {
                let _ = std::fs::remove_file(home.join("romevi-probe.txt"));
                "written".to_owned()
            })
            .map_err(error),
    );
    let temp = std::env::temp_dir().join("romevi-probe.txt");
    say(
        &format!(
            "writing its own temporary folder ({})",
            std::env::temp_dir().display()
        ),
        std::fs::write(&temp, b"x")
            .map(|()| {
                let _ = std::fs::remove_file(&temp);
                "written".to_owned()
            })
            .map_err(error),
    );
    say(
        "reading the folder it runs from",
        std::env::current_exe()
            .and_then(|exe| std::fs::read(exe).map(|bytes| format!("{} bytes", bytes.len())))
            .map_err(error),
    );
    say(
        "starting another program (cmd.exe)",
        std::process::Command::new("cmd.exe")
            .args(["/c", "exit"])
            .status()
            .map(|status| status.to_string())
            .map_err(error),
    );
    say(
        "a program on this PC (loopback)",
        TcpStream::connect_timeout(&loopback.parse().unwrap(), Duration::from_secs(2))
            .map(|_| "connected".to_owned())
            .map_err(error),
    );
    use std::net::ToSocketAddrs;
    let web = ("example.com", 443)
        .to_socket_addrs()
        .map_err(error)
        .and_then(|mut addresses| {
            let address = addresses.next().ok_or("no address")?;
            TcpStream::connect_timeout(&address, Duration::from_secs(3))
                .map(|_| format!("connected to {address}"))
                .map_err(error)
        });
    say(
        &format!(
            "the internet (example.com:443){}",
            if network {
                ", started with the network"
            } else {
                ""
            }
        ),
        web,
    );
    // The game: the process that started this one.
    let pid: u32 = std::env::var("ROMEVI_PROBE_PARENT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let explorer = {
        use windows::Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenProcess, PROCESS_VM_READ},
        };
        // SAFETY: a plain call; the handle is closed.
        unsafe {
            OpenProcess(PROCESS_VM_READ, false, pid)
                .map(|handle| {
                    let _ = CloseHandle(handle);
                    "opened".to_owned()
                })
                .map_err(|e| e.to_string())
        }
    };
    say(
        &format!("reading the game's memory (process {pid})"),
        explorer,
    );
    let clipboard = {
        use windows::Win32::System::DataExchange::{
            CloseClipboard, GetClipboardData, OpenClipboard,
        };
        // SAFETY: plain calls; the clipboard is closed.
        unsafe {
            OpenClipboard(None)
                .map_err(|e| e.to_string())
                .and_then(|()| {
                    let data = GetClipboardData(13)
                        .map(|_| "read".to_owned())
                        .map_err(|e| e.to_string());
                    let _ = CloseClipboard();
                    data
                })
        }
    };
    say("reading the clipboard", clipboard);
    let memory: Result<String, String> = std::panic::catch_unwind(|| {
        let mut held = Vec::new();
        for _ in 0..64 {
            let mut block = Vec::<u8>::new();
            if block.try_reserve_exact(64 << 20).is_err() {
                break;
            }
            block.resize(64 << 20, 1);
            held.push(block);
        }
        held.len() * 64
    })
    .map(|megabytes| format!("{megabytes} MiB committed of 4096 asked"))
    .map_err(|_| "panicked".to_owned());
    say("taking 4 GiB of memory", memory);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(at) = args.iter().position(|arg| arg == "--control-out") {
        let output = args[at + 1].parse().unwrap();
        let loopback = std::env::var("ROMEVI_PROBE_LOOPBACK").unwrap_or_default();
        let secret = std::env::var("ROMEVI_PROBE_SECRET").unwrap_or_default();
        let network = std::env::var("ROMEVI_PROBE_NETWORK").is_ok_and(|v| v == "1");
        inside(output, &loopback, &secret, network);
        return;
    }
    // A copy in a folder of its own, as the game's `nui\` folder: the sandbox is granted it.
    let folder = std::env::temp_dir().join(format!("romevi-probe-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let program = folder.join("probe.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    // A program of the player's listening on this PC, and a file of theirs.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let loopback = listener.local_addr().unwrap().to_string();
    let secret =
        std::env::temp_dir().join(format!("romevi-probe-secret-{}.txt", std::process::id()));
    std::fs::write(&secret, "the player's secret").unwrap();
    let picture = Shared::create().unwrap();
    println!("under Wine: {}", launch::under_wine());
    for network in [false, true] {
        // SAFETY: set before the child starts, read by it; no other thread reads them.
        unsafe {
            std::env::set_var("ROMEVI_PROBE_LOOPBACK", &loopback);
            std::env::set_var("ROMEVI_PROBE_PARENT", std::process::id().to_string());
            std::env::set_var("ROMEVI_PROBE_SECRET", &secret);
            std::env::set_var("ROMEVI_PROBE_NETWORK", if network { "1" } else { "0" });
        }
        let options = Options {
            network,
            width: 1920,
            height: 1080,
            limits: Limits {
                memory: 1 << 30,
                ..Limits::default()
            },
            strict_handles: true,
            priority: launch::Priority::AboveNormal,
        };
        let host = launch::start(&program, &picture, &options).expect("the probe did not start");
        println!(
            "--- started {} (network {network}), isolation {:?}",
            host.id, host.isolation
        );
        assert!(network || host.isolation != Isolation::Container || !launch::under_wine());
        let mut input = BufReader::new(host.from_host.try_clone().unwrap());
        while let Ok(Some(message)) = ipc::read::<FromHost>(&mut input) {
            if let FromHost::Log { text } = message {
                println!("{text}");
            }
        }
        for _ in 0..50 {
            if let Some(code) = host.ended() {
                println!("--- ended with {code:#x}");
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut rest = Vec::new();
        let _ = input.read_to_end(&mut rest);
    }
    let _ = std::fs::remove_file(&secret);
    let _ = std::fs::remove_dir_all(&folder);
}
