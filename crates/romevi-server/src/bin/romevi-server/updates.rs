// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's updates around a run: a staged build put in place at start, the updater a run
//! keeps, the restart into a build it staged, and the way back when that build does not start.
use anyhow::{Context, Result};
use romevi_server::identity::auth::portal::DEFAULT_PORTAL;
use romevi_server::portal::PortalError;
use romevi_server::update::{
    self, ConfigFits, Fits, Installed, Options, PortalDownloads, Start, ThisBuild, Updater,
};
use romevi_server::{config::Settings, error, info, warn};
use std::{
    env,
    path::{Path, PathBuf},
    process::exit,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, channel},
    },
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

/// The exit code of a minded server that wants the build it staged put in place and run
/// ([`crate::mind`]).
pub(crate) const RESTART_CODE: i32 = 75;
/// How long a build on trial may take from its lease to being ready before it is taken back: a
/// server with many and large resources needs minutes.
const READY_WITHIN: Duration = Duration::from_secs(20 * 60);

/// How long a start waits for the portal to name the newest build, and for a newer one to be
/// downloaded and checked. After that the server starts, and the look goes on beside it.
const ANSWER_WITHIN: Duration = Duration::from_secs(5);
const DOWNLOAD_WITHIN: Duration = Duration::from_secs(60);

/// The program of this run, before any setting is read.
#[derive(Clone)]
pub(crate) struct Program {
    pub(crate) this: ThisBuild,
    /// The program this run started from.
    pub(crate) path: PathBuf,
    /// The updates folder beside it.
    pub(crate) folder: PathBuf,
    /// Another process of the same program started this one and waits for it.
    minded: bool,
}

impl Program {
    /// Waits for a run of this folder that is restarting to be gone, and counts this start: a
    /// build that did not come up in its starts before is taken back here, and the one before
    /// runs in its place.
    /// `minds`: this process will mind the server and not be it.
    pub(crate) fn starts(minds: bool) -> Result<Self> {
        let path = env::current_exe().context("finding the server program")?;
        let program = Self {
            this: ThisBuild::current(),
            folder: update::folder(&path),
            path,
            minded: crate::mind::is_minded(),
        };
        if !program.minded {
            update::wait_for_earlier_run(&program.folder);
            // The process that minds a server counts its starts itself.
            if !minds && program.begin(program.this.build) == Start::GoBack {
                program.take_back("it did not come up in its last starts");
            }
        }
        Ok(program)
    }

    /// Counts a start of build `this`.
    pub(crate) fn begin(&self, this: Option<u64>) -> Start {
        update::begin(&self.folder, &self.path, this)
    }

    pub(crate) fn on_trial(&self) -> bool {
        update::on_trial(&self.folder, self.this.build)
    }

    /// This run ended with `error`. A build on trial is taken back, unless the portal was not
    /// there; then the build before runs, and this does not return.
    pub(crate) fn failed(&self, error: anyhow::Error) -> anyhow::Error {
        if !self.on_trial() {
            return error;
        }
        if portal_is_away(&error) {
            update::not_its_fault(&self.folder);
            return error;
        }
        romevi_server::error!("update", "{error:#}");
        if self.minded {
            // The minding process takes the build back.
            return error;
        }
        self.take_back("it did not start");
        error
    }

    /// Takes this run's build back and runs the one before; returns only when that failed.
    fn take_back(&self, why: &str) {
        let Some(this) = self.this.build else { return };
        if put_back(self, this, why).is_some() {
            let error = update::run_again(&self.path, &self.folder);
            error!("update", "{error:#}");
        }
    }

    /// Puts the staged build in place of `this` one; its number when it did.
    pub(crate) fn put_staged_in_place(&self, this: Option<u64>) -> Option<u64> {
        match update::apply_staged(&self.folder, &self.path, this) {
            Ok(None) => None,
            Ok(Some(build)) => {
                info!(
                    "update",
                    "build {build} is in place (the files it replaced are in {}); starting it",
                    self.folder.join("previous").display()
                );
                Some(build)
            }
            Err(error) => {
                warn!("update", "{error:#}");
                None
            }
        }
    }
}

/// Puts the files of the build before back in place of build `this`: the number of the build
/// before, if it is known. None when the files could not be put back.
pub(crate) fn put_back(program: &Program, this: u64, why: &str) -> Option<Option<u64>> {
    match update::go_back(&program.folder, &program.path, this) {
        Ok(before) => {
            warn!(
                "update",
                "build {this} is taken back ({why}): the build before runs again, and build {this} is not installed again. A newer one will be"
            );
            Some(before)
        }
        Err(error) => {
            error!("update", "build {this} could not be taken back: {error:#}");
            None
        }
    }
}

/// Whether `error` is only that the portal did not answer.
pub(crate) fn portal_is_away(error: &anyhow::Error) -> bool {
    error
        .chain()
        .filter_map(|cause| cause.downcast_ref::<PortalError>())
        .any(|cause| matches!(cause, PortalError::Unavailable(_)))
}

/// Whether the server started itself again, so nobody sees this start fail.
pub(crate) fn restarted() -> bool {
    env::var_os(update::RESTARTED).is_some()
}

/// What a run knows of its updates.
pub(crate) struct Updates {
    options: Options,
    program: Program,
    /// server.toml, which a new build must be able to read.
    config: PathBuf,
    /// The license key, kept only with the Dev channel: the portal lists Dev
    /// builds only to a server whose key's owner has the developer role. Never logged.
    license_key: Option<Zeroizing<String>>,
    /// The server is up.
    ready: AtomicBool,
    /// The updater comes from here once the look that began with the start is over.
    looking: Mutex<Option<Receiver<Updater>>>,
}

impl Updates {
    /// Read once server.toml (`config`) is, before anything is opened or bound: puts a staged
    /// build in place and runs it, one found just now too (this run then ends, unless that failed).
    pub(crate) fn at_start(program: Program, settings: &Settings, config: &Path) -> Result<Self> {
        let options = Options::from_variables(&settings.convars).context("server.toml")?;
        let license_key = settings
            .license_key
            .clone()
            .filter(|_| options.follows_dev())
            .map(Zeroizing::new);
        let updates = Self {
            options,
            program,
            config: config.to_path_buf(),
            license_key,
            ready: false.into(),
            looking: Mutex::default(),
        };
        updates.say_how();
        if !updates.program.this.image && updates.staged_fits() {
            updates.take_over();
        }
        if updates.look_first() && updates.staged_fits() {
            updates.take_over();
        }
        Ok(updates)
    }

    /// Looks for a newer build before anything is opened, so that it runs before the first
    /// players come; true when one is staged. The start waits only a little for it. A build on
    /// trial shows first that it runs, and one that cannot install anything looks later.
    fn look_first(&self) -> bool {
        let this = self.program.this;
        if this.build.is_none() || this.image || self.program.on_trial() {
            return false;
        }
        let mut updater = self.fresh_updater();
        let downloading = updater.downloading();
        let (done, looked) = channel();
        let started = thread::Builder::new()
            .name("romevi-update-start".into())
            .spawn(move || {
                updater.tick(Instant::now(), None);
                // Nobody waits any more only when the server is closing.
                let _ = done.send(updater);
            });
        if started.is_err() {
            return false;
        }
        let mut answer = looked.recv_timeout(ANSWER_WITHIN);
        if matches!(answer, Err(RecvTimeoutError::Timeout)) && downloading.load(Ordering::Acquire) {
            answer = looked.recv_timeout(DOWNLOAD_WITHIN);
        }
        let (staged, looking) = match answer {
            // The running server goes on with it. After a take-over that failed it looks anew.
            Ok(updater) if updater.staged().is_none() => {
                let (again, looked) = channel();
                let _ = again.send(updater);
                (false, Some(looked))
            }
            Ok(_) => (true, None),
            Err(RecvTimeoutError::Timeout) => {
                info!(
                    "update",
                    "the look for a newer build takes long: the server starts meanwhile"
                );
                (false, Some(looked))
            }
            Err(RecvTimeoutError::Disconnected) => (false, None),
        };
        *self.looking.lock().unwrap_or_else(|e| e.into_inner()) = looking;
        staged
    }

    /// Whether a build is staged that can read this server's files; one that cannot stays there,
    /// and the log says why.
    fn staged_fits(&self) -> bool {
        let Some((build, program)) = update::waiting(&self.program.folder, self.program.this.build)
        else {
            return false;
        };
        match self.fits().fits(&program) {
            Ok(()) => true,
            Err(error) => {
                warn!(
                    "update",
                    "build {build} is ready but does not take this server's files, so this start stays on its build. Build {build} says: {error:#}"
                );
                false
            }
        }
    }

    fn fits(&self) -> ConfigFits {
        ConfigFits {
            config: self.config.clone(),
        }
    }

    /// Runs the staged build in place of this one; returns only when that failed, with this
    /// build's files in place again.
    fn take_over(&self) {
        if self.program.minded {
            romevi_server::log::flush();
            exit(RESTART_CODE);
        }
        let placed = self.program.put_staged_in_place(self.program.this.build);
        let Some(build) = placed else { return };
        let error = update::run_again(&self.program.path, &self.program.folder);
        put_back(&self.program, build, &format!("{error:#}"));
    }

    /// The program this run started from (once a build was put in place, the running program's own
    /// path may name the one it replaced).
    pub(crate) fn path(&self) -> &Path {
        &self.program.path
    }

    /// The updater for this run; waits for the look that began with the start.
    pub(crate) fn updater(&self) -> Updater {
        let looking = self
            .looking
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let looked = looking.and_then(|looking| looking.recv().ok());
        looked.unwrap_or_else(|| self.fresh_updater())
    }

    /// An updater that has not looked yet, asking the portal (with the license key for Dev).
    fn fresh_updater(&self) -> Updater {
        let license_key = self.license_key.as_deref().map(String::as_str);
        Updater::new(
            Box::new(PortalDownloads::new(DEFAULT_PORTAL, license_key)),
            self.options.clone(),
            Installed {
                this: self.program.this,
                folder: self.program.folder.clone(),
                fits: Box::new(self.fits()),
            },
        )
    }

    /// Runs the staged build, now that this server is closed; when it could not be put in place
    /// or run, this build again.
    pub(crate) fn restart(&self) -> ! {
        self.take_over();
        let error = update::run_again(&self.program.path, &self.program.folder);
        error!("update", "{error:#}");
        exit(1)
    }

    /// From here on the start is this program's own work: a build on trial that is not ready in
    /// time is taken back.
    pub(crate) fn expect_ready(self: &std::sync::Arc<Self>) {
        if !self.program.on_trial() {
            return;
        }
        let updates = std::sync::Arc::clone(self);
        thread::spawn(move || {
            thread::sleep(READY_WITHIN);
            if !updates.ready.load(Ordering::Acquire) {
                updates.failed(anyhow::anyhow!("the server was not ready in time"));
            }
        });
    }

    /// The server is up.
    pub(crate) fn is_ready(&self) {
        self.ready.store(true, Ordering::Release);
    }

    /// The server closed: in the ordinary way (`code` 0), which ends a trial, or because it
    /// failed, which takes a build on trial back and runs the one before.
    pub(crate) fn closed(&self, code: i32) {
        let Some(this) = self.program.this.build.filter(|_| self.program.on_trial()) else {
            return;
        };
        if code == 0 {
            update::confirm(&self.program.folder, this);
        } else {
            self.failed(anyhow::anyhow!("the server failed"));
        }
    }

    /// [`Program::failed`], and the end of this process.
    fn failed(&self, error: anyhow::Error) -> ! {
        self.program.failed(error);
        romevi_server::log::flush();
        exit(1)
    }

    fn say_how(&self) {
        let (this, channel) = (self.program.this.label(), self.options.channel);
        let how = if self.program.this.image {
            "the container image is updated by pulling a new one"
        } else if self.program.this.build.is_none() {
            "a build made by hand does not update itself"
        } else if self.options.restart_when_empty {
            "newer builds are installed, and taken up once nobody plays or joins"
        } else {
            "newer builds are installed, and taken up at the next start"
        };
        info!("update", "{this} · channel {channel} · {how}");
    }
}
