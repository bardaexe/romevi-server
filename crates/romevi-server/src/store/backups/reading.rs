// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reading a whole backup on a thread of its own, for whoever cannot wait: to check it, or to
//! check it and note it for the next start.

use super::{Backup, Backups, Outcome, Reading, now, restore};
use anyhow::{Context, bail};
use std::sync::Arc;

impl Backups {
    /// [`Backups::check`] on a thread of its own; an error at once when there is no such backup
    /// or one is being read already. How it went is in
    /// [`Backups::state`] and in the log.
    pub fn start_check(self: &Arc<Self>, name: &str) -> anyhow::Result<()> {
        self.start_reading(name, false)
    }

    /// [`Backups::restore_at_next_start`] on a thread of its own, likewise.
    pub fn start_restore(self: &Arc<Self>, name: &str) -> anyhow::Result<()> {
        self.start_reading(name, true)
    }

    fn start_reading(self: &Arc<Self>, name: &str, restore: bool) -> anyhow::Result<()> {
        let backup = self.opened(name)?.backup;
        if restore {
            self.fits(&backup)?;
        }
        let name = backup.name;
        {
            let mut state = self.now();
            if let Some(reading) = &state.reading {
                bail!("the backup {} is being read already", reading.name);
            }
            state.read = None;
            state.reading = Some(Reading {
                name: name.clone(),
                restore,
            });
        }
        let this = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("romevi-backup-check".into())
            .spawn(move || this.read(&name));
        if let Err(error) = spawned {
            self.now().reading = None;
            return Err(error).context("reading the backup");
        }
        Ok(())
    }

    fn read(&self, name: &str) {
        // A mistake of ours in it must not leave it "being read" for good.
        let check = std::panic::AssertUnwindSafe(|| self.check(name));
        let checked = std::panic::catch_unwind(check)
            .unwrap_or_else(|_| Err(anyhow::anyhow!("the server failed on it")));
        let came = self.have_read(checked);
        self.now().read = Some(Outcome {
            at: now(),
            name: Some(name.to_owned()),
            error: came.as_ref().err().map(|error| format!("{error:#}")),
        });
        match came {
            Ok((backup, true)) => info!(
                "server",
                "the backup {} is whole and is put back at the next start, after a backup of what is there then; backup cancel takes this back",
                backup.name
            ),
            Ok((backup, false)) => info!(
                "server",
                "the backup {} is whole: {}",
                backup.name,
                backup.about()
            ),
            Err(error) => error!("server", "the backup {name}: {error:#}"),
        }
    }

    /// Ends the reading, and notes a backup that is whole for the next start, unless that was taken back meanwhile;
    /// whether it did.
    fn have_read(&self, checked: anyhow::Result<Backup>) -> anyhow::Result<(Backup, bool)> {
        let mut state = self.now();
        let reading = state.reading.take();
        let backup = checked?;
        let wanted = reading.is_some_and(|reading| reading.restore);
        if wanted {
            restore::note(&self.places, &backup.name)?;
            state.restore = Some(backup.name.clone());
        }
        Ok((backup, wanted))
    }
}
