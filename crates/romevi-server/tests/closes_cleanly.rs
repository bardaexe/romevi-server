// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The real program, a development server on this PC, asked to stop from outside its console: its
//! resources stop, what they save then is there at the next start, and it says why it stopped.
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, ChildStderr, Command, Stdio},
};

/// Says what the run before saved as it stopped, and saves the next number.
const KEEPS: &str = "
Resource.OnStarted(function(name)
    if name == Resource.Name then print('kept ' .. tostring(Storage.Get('stops') or 0)) end
end)
Resource.OnStopping(function(name)
    if name == Resource.Name then Storage.Set('stops', (Storage.Get('stops') or 0) + 1) end
end)
";
/// The console's line of a server that is up.
const READY: &str = "type help for commands";

/// A server's folder, removed with it.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("romevi-closes-{}", u64::from_le_bytes(random));
        let folder = std::env::temp_dir().join(name);
        let resource = folder.join("resources").join("keeps");
        fs::create_dir_all(&resource).unwrap();
        // Any free port: two tests may run at once.
        fs::write(
            folder.join("server.toml"),
            "[server]\ndevelopment = true\n[network]\nlisten = \"127.0.0.1:0\"\n[resources]\nstart = [\"keeps\"]\n",
        )
        .unwrap();
        fs::write(
            resource.join("manifest.toml"),
            "description = \"Counts its stops\"\nscripts = [\"server.lua\"]\n",
        )
        .unwrap();
        fs::write(resource.join("server.lua"), KEEPS).unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A running server, ended with the test if it still runs.
struct Running {
    child: Child,
    log: BufReader<ChildStderr>,
    said: String,
}

impl Running {
    fn start(folder: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_romevi-server"))
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let log = BufReader::new(child.stderr.take().unwrap());
        let mut running = Self {
            child,
            log,
            said: String::new(),
        };
        running.until(READY);
        running
    }

    /// Reads the log up to a line with `text`.
    fn until(&mut self, text: &str) {
        loop {
            let from = self.said.len();
            let read = self.log.read_line(&mut self.said).unwrap();
            assert_ne!(read, 0, "it ended without saying {text:?}: {}", self.said);
            if self.said[from..].contains(text) {
                return;
            }
        }
    }

    /// Reads the log to its end, which comes with the program's: its exit code and all it said.
    fn end(mut self) -> (Option<i32>, String) {
        while self.log.read_line(&mut self.said).unwrap() > 0 {}
        let code = self.child.wait().unwrap().code();
        (code, std::mem::take(&mut self.said))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Each of `ways` stops a run of one server; the run after it reads what was saved.
fn closes(ways: &[(&dyn Fn(u32), &str)]) {
    let folder = Folder::new();
    for (stops, (ask, why)) in ways.iter().enumerate() {
        let running = Running::start(&folder.0);
        ask(running.child.id());
        let (code, said) = running.end();
        assert_eq!(code, Some(0), "{said}");
        assert!(said.contains(&format!("kept {stops}")), "{said}");
        assert!(said.contains(&format!("stopping ({why})")), "{said}");
        assert!(said.trim_end().ends_with("stopped"), "{said}");
    }
}

#[cfg(unix)]
#[test]
fn a_signal_stops_the_server_as_quit_does() {
    let signal = |name: &'static str| {
        move |process: u32| {
            let sent = Command::new("kill")
                .args(["-s", name, &process.to_string()])
                .status();
            assert!(sent.unwrap().success());
        }
    };
    let why = "Ctrl+C, the service manager, or its terminal closed";
    closes(&[
        (&signal("HUP"), why),
        (&signal("TERM"), why),
        (&signal("INT"), why),
    ]);
}

/// The messages Windows sends, to the window the program keeps for them. A closing console cannot
/// be tested here: it needs a console window of its own.
#[cfg(windows)]
#[test]
fn the_end_of_the_session_stops_the_server_as_quit_does() {
    use windows::Win32::UI::WindowsAndMessaging::{WM_CLOSE, WM_ENDSESSION};
    closes(&[
        (
            &|process| tell(process, WM_ENDSESSION),
            "Windows signs out or shuts down",
        ),
        (
            &|process| tell(process, WM_CLOSE),
            "another program asked it to close",
        ),
        (
            &|process| tell(process, WM_ENDSESSION),
            "Windows signs out or shuts down",
        ),
    ]);
}

/// Sends `message` to the closing window of `process`, as true.
#[cfg(windows)]
#[allow(unsafe_code)]
fn tell(process: u32, message: u32) {
    use windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, PostMessageW},
    };
    use windows::core::w;
    let mut window = None;
    // SAFETY: plain calls; `owner` is this function's own.
    unsafe {
        loop {
            let found = FindWindowExW(None, window, w!("romevi-server-closing"), None).unwrap();
            let mut owner = 0;
            GetWindowThreadProcessId(found, Some(&raw mut owner));
            if owner == process {
                PostMessageW(Some(found), message, WPARAM(1), LPARAM(0)).unwrap();
                return;
            }
            window = Some(found);
        }
    }
}
