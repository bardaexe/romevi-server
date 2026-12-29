// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The running server and its mods: made ready before players join and the same until it stops,
//! checked against the portal's list, and looked up once for newer versions, of which the owner is
//! only told.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use anyhow::anyhow;
use romevi_mods::blocked::Blocked;

use super::hub::wall_clock;
use crate::Server;
use crate::app::Hub;
use crate::mods::blocklist::Keeper;
use crate::mods::desk::{Desk, blocks};
use crate::mods::newer::{Looked, look};
use crate::mods::store::Store;
use crate::mods::web::{Internet, Web};
use crate::mods::{Set, settings};

/// How often the list of blocked mods is read.
const LIST_EVERY: Duration = Duration::from_secs(5 * 60);
/// What players hear while programs cannot be checked against the list.
const NO_LIST: &str = "The list of blocked mods cannot be read right now. Try again later.";

/// Who looks after the mods.
struct Office {
    folder: PathBuf,
    web: Box<dyn Web>,
    keeper: Keeper,
}

impl Office {
    fn new(folder: &Path, portal: &str, web: Box<dyn Web>) -> Self {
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

/// The look for newer versions that began with the start; [`NewerMods::tell`] says what came of it.
#[derive(Default)]
pub struct NewerMods(Option<mpsc::Receiver<anyhow::Result<Looked>>>);

impl NewerMods {
    /// Looks in the background with what `office` knows now.
    fn look(folder: PathBuf, portal: &str, blocked: Option<Blocked>, set: Arc<Set>) -> Self {
        let web = Internet::quick(portal);
        let (done, looked) = mpsc::channel();
        let started = thread::Builder::new()
            .name("romevi-mods-newer".into())
            .spawn(move || {
                let desk = Desk {
                    folder: &folder,
                    web: &web,
                    blocked: blocked.as_ref(),
                };
                let looked = look(&desk);
                desk.tidy(&set);
                let _ = done.send(looked);
            });
        Self(started.is_ok().then_some(looked))
    }

    /// Says it as one block, once the look is over: call it when the start has said all it has to
    /// say. The start does not wait.
    pub fn tell(self) {
        let Some(looked) = self.0 else { return };
        let told = thread::Builder::new()
            .name("romevi-mods-tell".into())
            .spawn(move || match looked.recv() {
                Ok(Ok(looked)) => words(&looked)
                    .iter()
                    .for_each(|line| info!("mods", "{line}")),
                Ok(Err(why)) => debug!("mods", "no look for newer versions: {why:#}"),
                Err(_) => {}
            });
        if let Err(why) = told {
            debug!("mods", "{why}");
        }
    }
}

/// The lines about newer versions.
fn words(looked: &Looked) -> Vec<String> {
    let mut lines = Vec::new();
    if !looked.newer.is_empty() {
        lines.push(format!(
            "newer versions of mods are out. None is taken by itself: write it in {}, it counts from the next start",
            settings::FILE
        ));
    }
    for one in &looked.newer {
        let gone = if one.gone {
            format!(
                ", and players who do not have {} yet can no longer fetch it from ViperMods",
                one.now
            )
        } else {
            String::new()
        };
        let out = format!(
            "  {} {} is in use, {} is out{gone}",
            one.id, one.now, one.newest
        );
        lines.push(match &one.refused {
            Some(why) => format!("{out}, but this server cannot take it now: {why}"),
            None => {
                let table = format!("[mod.{}]", one.id);
                let how = if one.written {
                    format!("change the line below {table} to")
                } else {
                    format!("write below {table}")
                };
                format!("{out}: {how} version = \"{}\"", one.newest)
            }
        });
    }
    if !looked.silent.is_empty() {
        lines.push(format!(
            "no answer about newer versions of: {}",
            looked.silent.join(", ")
        ));
    } else if looked.newer.is_empty() && looked.newest > 0 {
        lines.push("every mod has its newest version".to_owned());
    }
    lines
}

impl Server {
    /// Makes the mods of `mods.toml` in `folder` ready, before the resources start: every one,
    /// or the server does not start. `portal` is where the list of blocked mods lies. The look for
    /// newer versions goes on beside the start.
    pub fn set_mods(&self, folder: &Path, portal: &str) -> anyhow::Result<NewerMods> {
        let wanted = settings::read(folder)?;
        if wanted.is_empty() {
            return Ok(NewerMods::default());
        }
        for warning in settings::warnings(&wanted) {
            warn!("mods", "{warning}");
        }
        let mut office = Office::new(folder, portal, Box::new(Internet::new(portal)));
        office.read_list();
        let set = office
            .desk()
            .prepare()
            .map_err(|why| anyhow!("the server does not start without its mods: {why:#}"))?;
        let set = Arc::new(set);
        office.desk().tidy(&set);
        self.shared.mods.put(Arc::clone(&set));
        self.shared.tell_mods();
        self.shared.check_blocked(&office);
        let blocked = office.keeper.list().cloned();
        let newer = NewerMods::look(folder.to_owned(), portal, blocked, set);
        let weak = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-mods".into())
            .spawn(move || {
                loop {
                    thread::sleep(LIST_EVERY);
                    let Some(shared) = weak.upgrade() else { return };
                    office.read_list();
                    shared.check_blocked(&office);
                }
            })?;
        Ok(newer)
    }
}

impl Hub {
    /// Says which mods players join with, each with its exact file.
    fn tell_mods(&self) {
        let set = self.mods.set();
        for one in &set.mods {
            let row = &one.row;
            let kind = if row.program { "a program" } else { "files" };
            let by = if row.creator.is_empty() {
                "this server"
            } else {
                &row.creator
            };
            info!(
                "mods",
                "{} {} by {by} ({kind}, SHA-256 {})", row.name, row.version, row.sha256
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::newer::Newer;

    #[test]
    fn newer_versions_are_one_block_with_the_line_to_write() {
        let newer = |id: &str, written, refused: Option<&str>| Newer {
            id: id.into(),
            now: "1.4.0".into(),
            newest: "1.5.0".into(),
            written,
            refused: refused.map(str::to_owned),
            gone: id == "signs",
        };
        let mut looked = Looked {
            newer: vec![
                newer("benches", false, None),
                newer("signs", true, None),
                newer("menu", true, Some("blocked")),
            ],
            silent: vec!["lamps".into()],
            newest: 2,
        };
        assert_eq!(
            words(&looked),
            [
                "newer versions of mods are out. None is taken by itself: write it in mods.toml, it counts from the next start",
                "  benches 1.4.0 is in use, 1.5.0 is out: write below [mod.benches] version = \"1.5.0\"",
                "  signs 1.4.0 is in use, 1.5.0 is out, and players who do not have 1.4.0 yet can no longer fetch it from ViperMods: change the line below [mod.signs] to version = \"1.5.0\"",
                "  menu 1.4.0 is in use, 1.5.0 is out, but this server cannot take it now: blocked",
                "no answer about newer versions of: lamps",
            ]
        );
        looked.newer.clear();
        looked.silent.clear();
        assert_eq!(words(&looked), ["every mod has its newest version"]);
        assert!(words(&Looked::default()).is_empty());
    }
}
