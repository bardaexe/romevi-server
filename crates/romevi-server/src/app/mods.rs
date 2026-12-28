// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The running server and its mods: made ready before players join, changed only on the owner's
//! word and never under players without a warning, checked against the portal's list, and looked
//! after for newer versions, of which the owner is only told.

use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use romevi_mods::blocked::Blocked;

use super::hub::wall_clock;
use crate::Server;
use crate::app::Hub;
use crate::mods::blocklist::Keeper;
use crate::mods::board::CHANGED;
use crate::mods::desk::{Desk, Prepared, blocks};
use crate::mods::store::Store;
use crate::mods::web::{Internet, Web};
use crate::mods::{Set, settings};

/// How often the worker looks whether something is due.
const STEP: Duration = Duration::from_secs(10);
/// How often the list of blocked mods is read.
const LIST_EVERY: Duration = Duration::from_secs(5 * 60);
/// How often the sources are asked for newer versions.
const NEWER_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// What players hear while programs cannot be checked against the list.
const NO_LIST: &str = "The list of blocked mods cannot be read right now. Try again later.";

/// Who looks after the mods.
pub(crate) struct Office {
    folder: PathBuf,
    web: Box<dyn Web>,
    keeper: Keeper,
}

impl Office {
    pub(crate) fn new(folder: &Path, portal: &str, web: Box<dyn Web>) -> Self {
        Self {
            keeper: Keeper::new(Store::of(folder).folder(), portal, wall_clock()),
            folder: folder.to_owned(),
            web,
        }
    }

    fn desk(&self) -> Desk<'_> {
        Desk {
            folder: &self.folder,
            web: self.web.as_ref(),
            blocked: self.keeper.list(),
        }
    }

    /// Read the list of blocked mods; the one kept counts when that fails.
    fn read_list(&mut self) {
        if let Err(why) = self.keeper.refresh(self.web.as_ref(), wall_clock()) {
            debug!("mods", "the list of blocked mods was not read: {why:#}");
        }
    }
}

/// Why nobody may join with `set` at `now`: a mod of it is blocked, or programs cannot be checked.
/// `development` servers are on their owner's PC: they start before the portal has a list.
fn closed(set: &Set, list: Option<&Blocked>, now: u64, development: bool) -> Option<String> {
    let blocked = set.mods.iter().find_map(|one| {
        let why = blocks(list?, one)?;
        Some(format!(
            "This server's mod {} is blocked: {why}",
            one.row.name
        ))
    });
    let unread = set.programs() > 0 && !development && !list.is_some_and(|list| list.recent(now));
    blocked.or_else(|| unread.then(|| NO_LIST.to_owned()))
}

impl Server {
    /// Makes the mods of `mods.toml` in `folder` ready, before the resources start: every one,
    /// or the server does not start. `portal` is where the list of blocked mods lies.
    pub fn set_mods(&self, folder: &Path, portal: &str) -> anyhow::Result<()> {
        let mut office = Office::new(folder, portal, Box::new(Internet::new(portal)));
        if !settings::read(folder)?.is_empty() {
            office.read_list();
            let prepared = office.desk().prepare();
            let Prepared { set, notes } =
                prepared.context("the server's mods (romevi-server mod check says more)")?;
            for note in notes {
                error!("mods", "{note}");
            }
            office.desk().tidy(&set);
            self.shared.mods.put(Arc::new(set));
            self.shared.tell_mods();
            self.shared.check_blocked(&office);
        }
        *self.shared.office() = Some(office);
        let weak = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-mods".into())
            .spawn(move || {
                let mut due = Due::now();
                while let Some(shared) = weak.upgrade() {
                    shared.look_after_mods(&mut due);
                    drop(shared);
                    thread::sleep(STEP);
                }
            })?;
        Ok(())
    }
}

/// When the worker does what next.
struct Due {
    list: Instant,
    newer: Instant,
}

impl Due {
    fn now() -> Self {
        let now = Instant::now();
        Self {
            list: now + LIST_EVERY,
            newer: now,
        }
    }
}

impl Hub {
    fn office(&self) -> MutexGuard<'_, Option<Office>> {
        self.mods_office.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Says which mods players join with, each with its exact file.
    fn tell_mods(&self) {
        let set = self.mods.set();
        for one in &set.mods {
            let row = &one.row;
            let kind = if row.program { "a program" } else { "files" };
            info!(
                "mods",
                "{} {} by {} ({kind}, SHA-256 {})", row.name, row.version, row.creator, row.sha256
            );
        }
        if set.programs() > 0 {
            warn!(
                "mods",
                "programs among the mods run on every player's PC with all their rights: ROME VI \
                 cannot check that they are safe, and players are warned"
            );
        }
    }

    /// Closes the server to players while a mod is blocked, or programs cannot be checked. Those
    /// who play on a blocked mod leave.
    fn check_blocked(&self, office: &Office) {
        let development = self.development.load(std::sync::atomic::Ordering::Acquire);
        let list = office.keeper.list();
        let set = self.mods.set();
        let why = closed(&set, list, wall_clock(), development);
        if !self.mods.close(why.clone()) {
            return;
        }
        match why {
            Some(why) => {
                error!("mods", "nobody can join: {why}");
                if why != NO_LIST {
                    self.empty(&why);
                }
            }
            None => info!("mods", "players can join again"),
        }
    }

    /// One step of the worker.
    fn look_after_mods(&self, due: &mut Due) {
        let mut office = self.office();
        let Some(office) = office.as_mut() else {
            return;
        };
        if let Some(set) = self.mods.waiting().filter(|_| self.present() == 0) {
            self.put_mods(office, set);
        }
        let now = Instant::now();
        if self.mods.set().mods.is_empty() {
            return;
        }
        if now >= due.list {
            due.list = now + LIST_EVERY;
            office.read_list();
            self.check_blocked(office);
        }
        if now >= due.newer {
            due.newer = now + NEWER_EVERY;
            for (id, version) in self
                .mods
                .found_newer(&office.desk().newer().unwrap_or_default())
            {
                info!(
                    "mods",
                    "{id} has a newer version, {version}: mod_update {id} takes it, nothing changes \
                     by itself"
                );
            }
        }
    }

    /// `set` is the server's from now on. Whoever is here, or came just now, joined with the one
    /// before and has to join again.
    fn put_mods(&self, office: &Office, set: Arc<Set>) {
        office.desk().tidy(&set);
        self.mods.put(set);
        self.empty(CHANGED);
        info!(
            "mods",
            "the mods changed; players join with these from now on:"
        );
        self.tell_mods();
        self.check_blocked(office);
    }

    /// The set as the owner's files have it now, waiting for its turn.
    fn await_mods(&self, office: &Office) -> anyhow::Result<bool> {
        let Prepared { set, notes } = office.desk().prepare()?;
        for note in notes {
            warn!("mods", "{note}");
        }
        Ok(self.mods.wait(set))
    }

    /// Runs `work` for the owner on a thread of its own: it asks the internet, and the console
    /// goes on meanwhile.
    fn for_the_owner(
        self: &Arc<Self>,
        work: impl FnOnce(&Hub, &mut Office) -> anyhow::Result<Vec<String>> + Send + 'static,
    ) {
        let shared = Arc::clone(self);
        let started = thread::Builder::new()
            .name("romevi-mods-owner".into())
            .spawn(move || {
                let mut office = shared.office();
                let Some(office) = office.as_mut() else {
                    return;
                };
                match work(&shared, office) {
                    Ok(said) => said.iter().for_each(|line| info!("mods", "{line}")),
                    Err(why) => error!("mods", "nothing changed: {why:#}"),
                }
            });
        if let Err(why) = started {
            error!("mods", "{why}");
        }
    }

    /// `mod_update`: mod `id` (none: every one) takes `version` or its newest.
    pub(crate) fn update_mods(self: &Arc<Self>, id: Option<String>, version: Option<String>) {
        self.for_the_owner(move |shared, office| {
            office.read_list();
            let mut said = office.desk().update(id.as_deref(), version.as_deref())?;
            said.push(shared.waits(shared.await_mods(office)?));
            Ok(said)
        });
    }

    /// `mod_back`: mod `id` takes the version it had before.
    pub(crate) fn mod_back(self: &Arc<Self>, id: String) {
        self.for_the_owner(move |shared, office| {
            let said = office.desk().back(&id)?;
            Ok(vec![said, shared.waits(shared.await_mods(office)?)])
        });
    }

    /// `mods_apply`: reads mods.toml again; with `now` the new set counts at once, and everyone
    /// has to join again.
    pub(crate) fn apply_mods(self: &Arc<Self>, now: bool) {
        self.for_the_owner(move |shared, office| {
            office.read_list();
            let other = shared.await_mods(office)?;
            if let Some(set) = shared.mods.waiting().filter(|_| now) {
                shared.put_mods(office, set);
                return Ok(Vec::new());
            }
            Ok(vec![shared.waits(other)])
        });
    }

    /// When a changed set counts, in words.
    fn waits(&self, other: bool) -> String {
        if other {
            "the new mods count from the next start, or as soon as nobody plays, waits or joins; \
             mods_apply now changes them at once, and every player has to join again"
                .to_owned()
        } else {
            "the server runs with these mods already".to_owned()
        }
    }
}
