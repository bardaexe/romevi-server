// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The updater's steps: a look for the newest build once at start, then what the owner's
//! settings say to do with a newer one. The time and the player count are given, so the steps
//! run the same in the tests as in the server.
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use super::apply::not_again;
use super::fits::Fits;
use super::options::{Options, RELEASE_CHANNEL, ThisBuild};
use super::release::{Newest, Release, ReleaseSource};
use super::stage::{in_place, stage, staged_in, staged_program};
use super::trial;

/// How soon the newest build is looked for again after the portal did not answer or a download
/// failed, and a staged one is asked again whether it can read this server's files.
pub const RETRY_EVERY: Duration = Duration::from_secs(30 * 60);

/// What the server does after a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing more: the next step comes later.
    Wait,
    /// Restart into the staged build of this number: nobody plays or joins.
    Restart(u64),
}

/// The server an [`Updater`] works for.
pub struct Installed {
    pub this: ThisBuild,
    /// The updates folder beside the program.
    pub folder: PathBuf,
    /// Says whether a new build can read this server's files.
    pub fits: Box<dyn Fits>,
}

/// Looks for newer builds and stages them.
pub struct Updater {
    source: Box<dyn ReleaseSource>,
    options: Options,
    server: Installed,
    /// The build whose files were in place when this run began.
    in_place_at_start: Option<u64>,
    /// When this build has run long enough for its trial to be over; none when it has none.
    trial_ends: Option<Instant>,
    trial: bool,
    /// The look of this start has succeeded: a running server looks no more.
    looked: bool,
    /// No look before this: the one before failed.
    look_again: Option<Instant>,
    /// A newer build is being downloaded.
    downloading: Arc<AtomicBool>,
    /// The build ready to take over.
    staged: Option<u64>,
    /// No restart before this: the new build could not read this server's files.
    not_before: Option<Instant>,
    /// The last thing said of a build, so it is said once.
    told: Option<String>,
    /// The portal refused Dev to this server at the last look, which the log said; it follows
    /// release until a look finds the key's owner is a developer.
    dev_refused: bool,
}

impl Updater {
    pub fn new(source: Box<dyn ReleaseSource>, options: Options, server: Installed) -> Self {
        Self {
            in_place_at_start: in_place(&server.folder),
            trial: trial::on_trial(&server.folder, server.this.build),
            source,
            options,
            server,
            trial_ends: None,
            looked: false,
            look_again: None,
            downloading: Arc::default(),
            staged: None,
            not_before: None,
            told: None,
            dev_refused: false,
        }
    }

    /// One step at `now`: the look of this start until it has succeeded once, then a restart into
    /// a staged build when the owner allows it and `present`, who plays or is joining (none when
    /// unknown), is zero.
    pub fn tick(&mut self, now: Instant, present: Option<usize>) -> Step {
        self.end_trial(now);
        if !self.looked && self.look_again.is_none_or(|due| now >= due) {
            self.looked = self.check(now);
            self.look_again = Some(now + RETRY_EVERY);
        }
        let Some(build) = self.staged else {
            return Step::Wait;
        };
        let may = self.options.restart_when_empty && present == Some(0);
        // Asked again right before: the owner may have changed the files since.
        if may && self.not_before.is_none_or(|time| now >= time) && self.reads_our_files(now) {
            return Step::Restart(build);
        }
        Step::Wait
    }

    /// Set while a newer build is being downloaded: a start waits a little longer for one.
    pub fn downloading(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.downloading)
    }

    /// The build that is ready to take over, if any.
    pub fn staged(&self) -> Option<u64> {
        self.staged
    }

    /// The channel followed: server.toml's, or release while the portal refuses Dev to this
    /// server's license key.
    pub fn following(&self) -> &'static str {
        if self.dev_refused {
            RELEASE_CHANNEL
        } else {
            self.options.channel
        }
    }

    /// This build has run for a while: it is not taken back any more.
    fn end_trial(&mut self, now: Instant) {
        let ends = *self.trial_ends.get_or_insert(now + trial::RUNS_FOR);
        if let Some(this) = self.server.this.build
            && self.trial
            && now >= ends
        {
            self.trial = false;
            trial::confirm(&self.server.folder, this);
            info!("update", "build {this} runs; the update is done");
        }
    }

    /// Looks for a newer build and installs it; false when that is to be tried again soon.
    fn check(&mut self, now: Instant) -> bool {
        let Some(platform) = self.server.this.platform else {
            return true;
        };
        let wanted = self.options.channel;
        let answer = match self.source.newest(wanted, platform) {
            Ok(Newest::DeveloperOnly) if wanted != RELEASE_CHANNEL => {
                self.refused_dev();
                self.source
                    .newest(RELEASE_CHANNEL, platform)
                    .map(|newest| (RELEASE_CHANNEL, newest))
            }
            answer => {
                if answer.is_ok() {
                    self.allowed(wanted);
                }
                answer.map(|newest| (wanted, newest))
            }
        };
        match answer {
            Err(error) => {
                warn!(
                    "update",
                    "could not look for a newer server build: {error:#}"
                );
                false
            }
            Ok((channel, Newest::Build(release))) => self.found(&release, channel, now),
            Ok((channel, Newest::Nothing | Newest::DeveloperOnly)) => {
                debug!("update", "no server build for {platform} on {channel} yet");
                true
            }
        }
    }

    /// The portal refused Dev: said once, and release is followed so fixes still come.
    fn refused_dev(&mut self) {
        if !self.dev_refused {
            self.dev_refused = true;
            warn!(
                "update",
                "sv_updatechannel {}: the owner of this server's license key is not a developer (Dev needs a license key whose owner has the developer role); following {RELEASE_CHANNEL}, so this server still gets fixes",
                self.options.channel
            );
        }
    }

    /// The portal answered for `channel`: after a refusal of Dev, the log says Dev is followed
    /// again.
    fn allowed(&mut self, channel: &str) {
        if self.dev_refused && channel != RELEASE_CHANNEL {
            self.dev_refused = false;
            info!(
                "update",
                "sv_updatechannel {channel}: the license key's owner is a developer now; following {channel}"
            );
        }
    }

    /// What to do with the newest build of `channel`; false when it is to be tried again soon.
    fn found(&mut self, release: &Release, channel: &str, now: Instant) -> bool {
        let build = release.build;
        let Some(this) = self.server.this.build else {
            self.tell(format!(
                "this is a build made by hand; the newest on {channel} is build {build}"
            ));
            return true;
        };
        if build <= this || self.staged == Some(build) {
            debug!(
                "update",
                "build {this} is the newest on {channel}, or is ready"
            );
            return true;
        }
        if self.server.this.image {
            self.tell(format!(
                "build {build} is out on {channel} (this is build {this}): pull the new image to update"
            ));
            return true;
        }
        if not_again(&self.server.folder, build) || self.in_place_at_start >= Some(build) {
            self.tell(format!(
                "build {build} was installed here before and taken back: build {this} stays until a newer one is out"
            ));
            return true;
        }
        if !can_write(&self.server.folder) {
            self.tell(format!(
                "build {build} is out on {channel} (this is build {this}), but the server may not write to its own folder, so it cannot install it: download it from the portal, or let the server's user write there"
            ));
            return true;
        }
        self.install(release, this, now)
    }

    /// Downloads, checks and stages `release`; false when that failed.
    fn install(&mut self, release: &Release, this: u64, now: Instant) -> bool {
        let build = release.build;
        let fetched = self.fetch(release, this);
        self.downloading.store(false, Ordering::Release);
        if let Err(error) = fetched {
            warn!("update", "build {build} could not be staged: {error:#}");
            return false;
        }
        self.staged = Some(build);
        self.not_before = None;
        if !self.reads_our_files(now) {
            // It is here: only its reading is tried again, at each restart that could be.
            return true;
        }
        info!(
            "update",
            "build {build} is checked and ready: it takes over {}",
            self.when()
        );
        true
    }

    /// Gets the files of `release` into the staged folder, unless they are there or already in
    /// place (another server that runs from this folder put them there).
    fn fetch(&self, release: &Release, this: u64) -> anyhow::Result<()> {
        let (folder, build) = (&self.server.folder, release.build);
        let _alone = lock(folder)?;
        if in_place(folder) == Some(build) || staged_in(folder) == Some(build) {
            return Ok(());
        }
        info!(
            "update",
            "build {build} is out (this is build {this}); downloading it"
        );
        self.downloading.store(true, Ordering::Release);
        let zip = self.source.download(release)?;
        stage(folder, release, &zip)
    }

    /// Whether the new build can read this server's files; if not, the log says why and no
    /// restart is tried for a while.
    fn reads_our_files(&mut self, now: Instant) -> bool {
        // None: its files are in place already, and another server runs on them.
        let Some(program) = staged_program(&self.server.folder) else {
            return true;
        };
        let Err(error) = self.server.fits.fits(&program) else {
            return true;
        };
        self.not_before = Some(now + RETRY_EVERY);
        let build = self.staged.unwrap_or_default();
        self.tell_wrong(format!("build {build} is ready but does not take this server's files, so the server stays on its build and tries again later. Build {build} says: {error:#}"));
        false
    }

    fn when(&self) -> &'static str {
        if self.options.restart_when_empty {
            "as soon as nobody plays or joins, or at the next start"
        } else {
            "at the next start"
        }
    }

    /// Says `message` unless it was the last thing said.
    fn tell(&mut self, message: String) {
        if self.told.as_ref() != Some(&message) {
            info!("update", "{message}");
            self.told = Some(message);
        }
    }

    fn tell_wrong(&mut self, message: String) {
        if self.told.as_ref() != Some(&message) {
            warn!("update", "{message}");
            self.told = Some(message);
        }
    }
}

/// The name of the lock two servers that run from one folder take turns by.
const TURNS: &str = "install.lock";
/// A file made and removed to see whether a folder can be written to.
const PROBE: &str = "probe";

/// Waits for this server's turn in the updates folder.
fn lock(folder: &Path) -> anyhow::Result<fs::File> {
    let file = fs::File::create(folder.join(TURNS))?;
    file.lock()?;
    Ok(file)
}

/// Whether the updates folder and the program's own can be written to.
fn can_write(folder: &Path) -> bool {
    let probe = |at: &Path| {
        // Its own name each time: whoever else probes the same folder does not remove it.
        let mut name = [0; 8];
        getrandom::fill(&mut name).map_err(|error| io::Error::other(error.to_string()))?;
        let file = at.join(format!("{PROBE}-{:016x}", u64::from_le_bytes(name)));
        fs::write(&file, b"").and_then(|()| fs::remove_file(&file))
    };
    let beside = folder.parent().map_or(Ok(()), probe);
    fs::create_dir_all(folder)
        .and(beside)
        .and_then(|()| probe(folder))
        .is_ok()
}
