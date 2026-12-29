// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The servers' pages' host cannot reach the player's own overlay, tried for real: this program
//! starts itself as the game starts that host (`romevi_nui::launch::start`), tells it the names
//! of the overlay's two links, which a server never learns, and it tries to open them. It also
//! says whether it was started to leave the game in front.
//!
//! It has no test harness, because it is also the program that is started.

#[cfg(windows)]
mod tried {
    use romevi_nui::{
        ipc,
        launch::{self, Isolation, Limits, Options, Priority, social::Links},
        shm::Shared,
    };
    use serde::{Deserialize, Serialize};
    use std::{
        fs::File,
        io::BufReader,
        os::windows::io::{FromRawHandle, RawHandle},
    };

    use windows::Win32::{
        System::Threading::{GetStartupInfoW, STARTF_USESHOWWINDOW, STARTUPINFOW},
        UI::WindowsAndMessaging::SW_SHOWNOACTIVATE,
    };

    /// What the started program is asked to open.
    #[derive(Serialize, Deserialize)]
    struct Names {
        picture: String,
        input: String,
    }

    /// Whether it could.
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Opened {
        picture: bool,
        input: bool,
        /// The names of the launcher's variables it was given.
        secrets: Vec<String>,
    }

    /// What the started program says.
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Said {
        opened: Opened,
        /// Its first visible window comes up without taking the front from the game.
        leaves_the_front: bool,
    }

    fn leaves_the_front() -> bool {
        let mut startup = STARTUPINFOW::default();
        // SAFETY: Windows fills the structure given.
        unsafe { GetStartupInfoW(&mut startup) };
        startup.dwFlags.contains(STARTF_USESHOWWINDOW)
            && i32::from(startup.wShowWindow) == SW_SHOWNOACTIVATE.0
    }

    fn open(names: &Names) -> Opened {
        Opened {
            picture: Shared::open(&names.picture).is_ok(),
            input: File::options().write(true).open(&names.input).is_ok(),
            secrets: std::env::vars()
                .map(|(name, _)| name)
                .filter(|name| name.starts_with("ROMEVI_LAUNCHER_"))
                .collect(),
        }
    }

    /// The program started locked down: it reads the names, tries, and says what it could.
    pub fn inside(args: &[String]) {
        let pipe = |name: &str| {
            let at = args.iter().position(|arg| arg == name).unwrap();
            let handle: usize = args[at + 1].parse().unwrap();
            // SAFETY: the handle this process was started with, for it alone.
            unsafe { File::from_raw_handle(handle as RawHandle) }
        };
        let names: Names = ipc::read(&mut BufReader::new(pipe("--control-in")))
            .unwrap()
            .unwrap();
        let said = Said {
            opened: open(&names),
            leaves_the_front: leaves_the_front(),
        };
        ipc::write(&mut pipe("--control-out"), &said).unwrap();
    }

    pub fn the_pages_host_cannot_open_the_overlay_s_picture_or_its_input() {
        // SAFETY: before any other thread of this program starts.
        unsafe { std::env::set_var("ROMEVI_LAUNCHER_SECRET", "not for a host") };
        // A folder of its own: the start opens the program's folder to the sandbox.
        let folder = std::env::temp_dir().join(format!("romevi-isolation-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("inside.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();

        let links = Links::new().unwrap();
        let names = Names {
            picture: links.picture_name.clone(),
            input: links.input_name.clone(),
        };
        let frame = Shared::create_sized(1, 1).unwrap();
        let options = Options {
            network: true,
            width: 1,
            height: 1,
            limits: Limits::default(),
            strict_handles: true,
            priority: Priority::Normal,
        };
        let host = launch::start(&program, &frame, &options).unwrap();
        let contained = host.isolation == Isolation::Container;
        ipc::write(&mut &host.to_host, &names).unwrap();
        let Said {
            opened,
            leaves_the_front,
        } = ipc::read(&mut BufReader::new(&host.from_host))
            .unwrap()
            .expect("the started program answers");
        drop(host);
        let _ = std::fs::remove_dir_all(&folder);
        assert!(leaves_the_front, "the host may take the front");
        if contained {
            assert_eq!(
                opened,
                Opened {
                    picture: false,
                    input: false,
                    secrets: Vec::new()
                }
            );
        } else {
            println!("under Wine nothing holds the host: {opened:?}");
        }
        // The same names open for the game, a plain process of the player's: they were right.
        let game = open(&names);
        assert!(game.picture && game.input);
    }
}

#[cfg(windows)]
fn main() {
    const NAME: &str = "the_pages_host_cannot_open_the_overlay_s_picture_or_its_input";
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--control-in") {
        tried::inside(&args);
    } else if args.iter().any(|arg| arg == "--list") {
        println!("{NAME}: test");
    } else {
        tried::the_pages_host_cannot_open_the_overlay_s_picture_or_its_input();
        println!("test {NAME} ... ok");
    }
}

#[cfg(not(windows))]
fn main() {}
