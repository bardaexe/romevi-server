// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `framework.log` in the ROME VI home folder: what the framework did, for bug reports. The logs
//! of the last game starts stay beside it, `framework.1.log` the newest of them.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const FILE: &str = "framework.log";

/// How many logs of earlier game starts are kept.
const EARLIER: u32 = 4;

/// The log of the game start `back` starts ago.
fn earlier(home: &Path, back: u32) -> PathBuf {
    match back {
        0 => home.join(FILE),
        back => home.join(format!("framework.{back}.log")),
    }
}

/// Moves each log on by one start; the oldest goes. One that cannot be moved (another program
/// has it open) stays where it is.
fn keep_earlier(home: &Path) {
    for back in (0..EARLIER).rev() {
        let _ = std::fs::rename(earlier(home, back), earlier(home, back + 1));
    }
}

/// Start logging to `home/framework.log`; the previous sessions' logs are kept. The folder is
/// made when it is not there yet (a new package has none). Logging is best effort: a folder
/// that cannot be written leaves the framework running without a log.
pub fn init(home: &Path) {
    // Hosting itself, the framework logs before it attaches: the same file goes on.
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| start(home));
}

fn start(home: &Path) {
    let _ = std::fs::create_dir_all(home);
    keep_earlier(home);
    let Ok(file) = std::fs::File::create(home.join(FILE)) else {
        return;
    };
    let _ = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .with_writer(Mutex::new(file))
        .try_init();
}

/// Where `print` in an in-game function goes: this game's log. Once, at attach.
pub fn register_logger() {
    romevi_script_loader::register_logger(|resource, message| {
        tracing::info!("[{resource}] {message}")
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logs_of_the_last_starts_are_kept_and_older_ones_go() {
        let home = std::env::temp_dir().join(format!("romevi-logs-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let starts = EARLIER + 3;
        for start in 0..starts {
            keep_earlier(&home);
            std::fs::write(home.join(FILE), start.to_string()).unwrap();
        }
        for back in 0..=EARLIER {
            let kept = std::fs::read_to_string(earlier(&home, back)).unwrap();
            assert_eq!(kept, (starts - 1 - back).to_string());
        }
        let count = std::fs::read_dir(&home).unwrap().count();
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(count, EARLIER as usize + 1);
    }
}
