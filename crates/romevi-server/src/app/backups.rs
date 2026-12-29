// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Backups by the clock (`[backups]` in server.toml), and the server's data opened for them.

use crate::app::Hub;
use crate::store::backups::LittleMemory;
pub(crate) use crate::store::backups::{Backup, Backups, Kind, now};
use crate::store::{
    backups::{
        Live, Places,
        settings::{DEFAULT_HOURS, DEFAULT_KEEP, EVERY_HOURS, KEEP},
    },
    database::Options,
};
use std::{
    path::PathBuf,
    sync::{Arc, Weak},
    time::Duration,
};

const SECONDS_PER_HOUR: u64 = 3600;
/// How often the clock is looked at.
const LOOK_EVERY: Duration = Duration::from_secs(20);
/// How long after the start the first backup is made at the earliest: the resources load first.
const AFTER_START: u64 = 60;
/// How long after a failed backup the next is tried.
const AFTER_FAILURE: u64 = SECONDS_PER_HOUR;
/// The same when there was too little memory for it, which another program may give back any moment.
const AFTER_LITTLE_MEMORY: u64 = 5 * 60;

/// What decides when a backup is due, in Unix seconds.
struct Clock {
    every_hours: u64,
    started: u64,
    /// When the last scheduled backup was made.
    last: Option<u64>,
    /// Before when none is tried, if the last one failed.
    not_before: Option<u64>,
}

impl Clock {
    /// When the next backup is due; never when they are off.
    fn due(&self) -> Option<u64> {
        if self.every_hours == 0 {
            return None;
        }
        let every = self.every_hours * SECONDS_PER_HOUR;
        let by_last = self.last.map_or(0, |last| last + every);
        let by_failure = self.not_before.unwrap_or(0);
        Some(by_last.max(by_failure).max(self.started + AFTER_START))
    }
}

/// How long after a backup failed with `error` the next is tried.
fn after(error: &anyhow::Error) -> u64 {
    if error.is::<LittleMemory>() {
        AFTER_LITTLE_MEMORY
    } else {
        AFTER_FAILURE
    }
}

/// The newest scheduled backup's time; one from the future (the PC's clock was wrong) counts as
/// made now, so that it does not hold the next ones up.
fn last_of(list: &[Backup], now: u64) -> Option<u64> {
    let scheduled = list.iter().filter(|backup| backup.kind == Kind::Scheduled);
    scheduled.map(|backup| backup.made.min(now)).max()
}

impl Hub {
    /// A variable that is a whole number.
    fn whole(&self, name: &str, otherwise: u64) -> u64 {
        let convars = self.convars.read().unwrap_or_else(|e| e.into_inner());
        let said = convars.get(name).and_then(|text| text.trim().parse().ok());
        said.unwrap_or(otherwise)
    }

    /// Opens the server's backups in `folder` and makes one by the clock from now on.
    pub(crate) fn open_backups(
        self: &Arc<Self>,
        folder: PathBuf,
        places: Places,
        database: Options,
    ) -> anyhow::Result<()> {
        let (profiles, world) = (Arc::downgrade(self), Arc::downgrade(self));
        let live = Live {
            profiles: Box::new(move || {
                let hub = profiles.upgrade();
                let accounts = hub.as_ref().and_then(|hub| hub.accounts.get());
                Ok(accounts.and_then(|accounts| accounts.store().snapshot()))
            }),
            flush_world: Box::new(move || {
                if let Some(hub) = world.upgrade()
                    && let Some(file) = hub.world_file.get()
                {
                    file.flush();
                }
            }),
        };
        let backups = Backups::new(folder, places, database, live);
        if self.data.backups.set(backups).is_err() {
            anyhow::bail!("the backups are already configured");
        }
        let hub = Arc::downgrade(self);
        std::thread::Builder::new()
            .name("romevi-backups".into())
            .spawn(move || by_the_clock(&hub))?;
        Ok(())
    }

    /// The backups, once the server has its files.
    pub(crate) fn backups(&self) -> Option<&Arc<Backups>> {
        self.data.backups.get()
    }
}

/// Makes the scheduled backups for as long as the server is there.
fn by_the_clock(hub: &Weak<Hub>) {
    let started = now();
    let mut not_before = None;
    let made = hub.upgrade().and_then(|hub| hub.backups()?.list().ok());
    let mut last = last_of(&made.unwrap_or_default(), started);
    loop {
        {
            let Some(hub) = hub.upgrade() else { return };
            let Some(backups) = hub.backups() else { return };
            let keep = hub.whole(KEEP, DEFAULT_KEEP);
            backups.set_keep(usize::try_from(keep).unwrap_or(usize::MAX));
            let clock = Clock {
                every_hours: hub.whole(EVERY_HOURS, DEFAULT_HOURS),
                started,
                last,
                not_before,
            };
            let due = clock.due();
            backups.set_next(due);
            let idle = backups.state().running.is_none();
            if idle && due.is_some_and(|due| due <= now()) {
                match backups.make_now(Kind::Scheduled, "") {
                    Ok(backup) => (last, not_before) = (Some(backup.made), None),
                    Err(error) => not_before = Some(now() + after(&error)),
                }
            }
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = SECONDS_PER_HOUR;

    #[test]
    fn a_backup_is_due_after_the_last_one_a_failure_or_the_start() {
        let mut clock = Clock {
            every_hours: 24,
            started: 1000 * HOUR,
            last: None,
            not_before: None,
        };
        assert_eq!(clock.due(), Some(1000 * HOUR + AFTER_START));
        clock.last = Some(990 * HOUR);
        assert_eq!(clock.due(), Some(1014 * HOUR));
        let failed = 1014 * HOUR;
        clock.not_before = Some(failed + after(&anyhow::anyhow!("the disk is full")));
        assert_eq!(clock.due(), Some(1015 * HOUR));
        clock.not_before = Some(failed + after(&LittleMemory.into()));
        assert_eq!(clock.due(), Some(failed + AFTER_LITTLE_MEMORY));
        clock.last = Some(10 * HOUR);
        clock.not_before = None;
        assert_eq!(clock.due(), Some(1000 * HOUR + AFTER_START), "long overdue");
        clock.every_hours = 0;
        assert_eq!(clock.due(), None);
    }
}
