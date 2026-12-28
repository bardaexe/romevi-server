// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a new build can read this server's files: the new program is asked, with its own
//! `check` command, before it takes the place of the one that runs. That command opens no
//! database and no port and asks nobody; that it answers also shows that the program runs here.
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, bail};

/// How long the new program may take to answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(120);
/// How often it is looked whether it has.
const LOOK_EVERY: Duration = Duration::from_millis(50);
/// The most of its answer that is shown, in characters.
const SHOWN: usize = 2000;

/// Says whether a new build fits this server.
pub trait Fits: Send {
    /// Asks `program`, the new build's; the error is what it says is wrong.
    fn fits(&self, program: &Path) -> anyhow::Result<()>;
}

/// The new program's `check` of the configuration that begins at this file.
pub struct ConfigFits {
    pub config: PathBuf,
}

impl Fits for ConfigFits {
    fn fits(&self, program: &Path) -> anyhow::Result<()> {
        let mut asked = Command::new(program)
            .args([
                "check".as_ref(),
                "--config".as_ref(),
                self.config.as_os_str(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("the new program does not run on this system")?;
        let errors = asked.stderr.take().context("the new program's answer")?;
        let said = thread::spawn(move || {
            let mut text = Vec::new();
            let _ = { errors }.read_to_end(&mut text);
            String::from_utf8_lossy(&text).into_owned()
        });
        let started = Instant::now();
        let status = loop {
            if let Some(status) = asked.try_wait()? {
                break status;
            }
            if started.elapsed() > ANSWER_WITHIN {
                let _ = asked.kill();
                let _ = asked.wait();
                bail!("the new program did not answer in time");
            }
            thread::sleep(LOOK_EVERY);
        };
        if status.success() {
            return Ok(());
        }
        let said = said.join().unwrap_or_default();
        let said: String = said.trim().chars().take(SHOWN).collect();
        match said.strip_prefix("Error: ").unwrap_or(&said) {
            "" => bail!("the new program ended with {status}"),
            said => bail!("{said}"),
        }
    }
}
