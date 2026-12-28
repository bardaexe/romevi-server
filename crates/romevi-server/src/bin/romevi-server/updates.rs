// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's updates around a run: a staged build put in place at start, the updater a run
//! keeps, and the restart into a build it staged.
use anyhow::{Context, Result};
use romevi_server::identity::auth::portal::DEFAULT_PORTAL;
use romevi_server::update::{self, Options, PortalDownloads, ThisBuild, Updater};
use romevi_server::{config::Settings, error, info, warn};
use std::{
    env,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

/// Waits until a run of this program's folder that restarted itself has exited: what
/// [`Updates::at_start`] does first, for a server that does not go through it (a development
/// server).
pub(crate) fn wait_for_earlier_run() -> Result<()> {
    let program = env::current_exe().context("finding the server program")?;
    update::wait_for_earlier_run(&update::folder(&program));
    Ok(())
}

/// What a run knows of its updates.
pub(crate) struct Updates {
    options: Options,
    this: ThisBuild,
    /// The program this run started from.
    program: PathBuf,
    /// The updates folder beside it.
    folder: PathBuf,
    /// The license key, kept only with the Dev channel: the portal lists Dev
    /// builds only to a server whose key's owner has the developer role. Never logged.
    license_key: Option<Zeroizing<String>>,
}

impl Updates {
    /// Read once server.toml is, before anything is opened or bound: waits for a run of this
    /// folder that is restarting to be gone, then puts a staged build in place and runs it
    /// (this run then ends, unless that failed).
    pub(crate) fn at_start(settings: &Settings) -> Result<Self> {
        let options = Options::from_variables(&settings.convars).context("server.toml")?;
        let this = ThisBuild::current();
        let program = env::current_exe().context("finding the server program")?;
        let folder = update::folder(&program);
        update::wait_for_earlier_run(&folder);
        let license_key = settings
            .license_key
            .clone()
            .filter(|_| options.follows_dev())
            .map(Zeroizing::new);
        let updates = Self {
            options,
            this,
            program,
            folder,
            license_key,
        };
        updates.say_how();
        if updates.options.install
            && !updates.this.image
            && let Some(build) = updates.put_staged_in_place()
        {
            let error = update::run_again(&updates.program, &updates.folder);
            warn!(
                "update",
                "{error:#}; this run goes on, and build {build} starts at the next start"
            );
        }
        Ok(updates)
    }

    /// The updater for this run, asking the portal (with the license key for Dev).
    pub(crate) fn updater(&self) -> Updater {
        let license_key = self.license_key.as_deref().map(String::as_str);
        Updater::new(
            Box::new(PortalDownloads::new(DEFAULT_PORTAL, license_key)),
            self.options.clone(),
            self.this,
            self.folder.clone(),
        )
    }

    /// The program this run started from, before any build was put in place (afterwards the
    /// running program's own path may name the replaced one).
    pub(crate) fn program(&self) -> &Path {
        &self.program
    }

    /// Puts the staged build in place and runs it; returns only when the program could not be
    /// started (the new build's files, once in place, start at the next start).
    pub(crate) fn restart(&self) {
        self.put_staged_in_place();
        let error = update::run_again(&self.program, &self.folder);
        error!("update", "{error:#}");
    }

    fn say_how(&self) {
        let (this, channel) = (self.this.label(), self.options.channel);
        let how = if self.this.image {
            "the container image is updated by pulling a new one"
        } else if !self.options.install {
            "newer builds are named, not installed (automatic = false under [updates])"
        } else if self.options.restart_when_empty {
            "newer builds are installed, and taken up once no player is on"
        } else {
            "newer builds are installed, and taken up at the next start"
        };
        info!("update", "{this} · channel {channel} · {how}");
    }

    /// Puts the staged build in place; its number when it did.
    fn put_staged_in_place(&self) -> Option<u64> {
        match update::apply_staged(&self.folder, &self.program, self.this.build) {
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
