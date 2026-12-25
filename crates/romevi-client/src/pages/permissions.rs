// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the player allows this server, as their launcher says it.
//!
//! The launcher asks the player once, before the join, about what the server said it wants
//! (`romevi_session::permission`), and keeps the answers on their PC. The game asks the launcher
//! every [`ASK_EVERY`] what is allowed now (`permissions`) and refuses everything else without a
//! question: nothing a server sends allows anything here. An answer taken back in the launcher
//! counts at the next ask. An older launcher, or none, allows nothing.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use romevi_session::permission::SITE;
use serde::Deserialize;
use serde_json::Value;

use crate::platform::launcher::{self, Link, Request};

/// How often the launcher is asked: a yes taken back there counts within this.
const ASK_EVERY: Duration = Duration::from_secs(2);
/// The steps each wait of [`ASK_EVERY`] is cut into, to see a stop sooner.
const WAIT_STEPS: u32 = 10;

/// A kind, with the site for a site.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
struct Wish {
    kind: String,
    #[serde(default)]
    what: Option<String>,
}

/// What the player allows now.
static ALLOWED: Mutex<BTreeSet<Wish>> = Mutex::new(BTreeSet::new());

fn allowed() -> std::sync::MutexGuard<'static, BTreeSet<Wish>> {
    ALLOWED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Of `sites`, those the player allowed for this server.
pub(crate) fn sites(sites: &[String]) -> Vec<String> {
    let allowed = allowed();
    let site_allowed = |site: &String| {
        allowed.contains(&Wish {
            kind: SITE.to_owned(),
            what: Some(site.clone()),
        })
    };
    sites
        .iter()
        .filter(|site| site_allowed(site))
        .cloned()
        .collect()
}

/// The game left the server: nothing the player allowed it counts for the next one.
pub(crate) fn clear() {
    allowed().clear();
}

/// Whether anything a server was allowed is held.
pub(crate) fn holds() -> bool {
    !allowed().is_empty()
}

/// What the launcher said to `permissions`.
#[derive(Debug, Default, Deserialize)]
struct Heard {
    #[serde(default)]
    allowed: BTreeSet<Wish>,
}

/// Take the launcher's answer; one it did not give this time changes nothing. The sites a server's
/// pages reach follow at once.
fn hear(heard: Result<Value, launcher::Error>) {
    let now = match heard {
        Ok(value) => {
            serde_json::from_value::<Heard>(value)
                .unwrap_or_default()
                .allowed
        }
        Err(launcher::Error::Refused(why)) => {
            tracing::debug!("permissions: this launcher allows a server nothing ({why})");
            BTreeSet::new()
        }
        Err(_) => return,
    };
    let sites = |all: &BTreeSet<Wish>| -> Vec<Wish> {
        all.iter()
            .filter(|wish| wish.kind == SITE)
            .cloned()
            .collect()
    };
    let changed = {
        let mut held = allowed();
        let changed = sites(&held) != sites(&now);
        *held = now;
        changed
    };
    if changed {
        crate::pages::host::reshow_with_sites();
    }
}

/// Asks the launcher what is allowed while the game is on the server; [`Stop`] ends it.
pub(crate) fn start(link: Link, counter: Arc<AtomicU64>) -> Stop {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let worker = std::thread::Builder::new()
        .name("romevi-permissions".into())
        .spawn(move || run(&link, &counter, &flag))
        .ok();
    Stop { stop, worker }
}

fn run(link: &Link, counter: &AtomicU64, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
        hear(link.request(n, &Request::Permissions));
        for _ in 0..WAIT_STEPS {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(ASK_EVERY / WAIT_STEPS);
        }
    }
    clear();
}

/// Ends the asking when finished or dropped.
pub(crate) struct Stop {
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Stop {
    pub(crate) fn finish(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// Held by each test that uses what is allowed: it is the game run's.
    pub(crate) static ALONE: Mutex<()> = Mutex::new(());

    #[test]
    fn a_page_reaches_what_the_launcher_allows_and_nothing_on_the_next_server() {
        const MAP: &str = "https://map.example.com";
        const RADIO: &str = "https://radio.example.com";
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let listed = [MAP.to_owned(), RADIO.to_owned()];
        let map_only = || Ok(json!({ "allowed": [{ "kind": "site", "what": MAP }] }));
        clear();
        assert!(
            sites(&listed).is_empty(),
            "nothing before the launcher said"
        );
        hear(map_only());
        assert_eq!(sites(&listed), [MAP]);
        assert!(holds());
        hear(Err(launcher::Error::Protocol));
        assert_eq!(sites(&listed), [MAP], "not answered this once");
        hear(Ok(
            json!({ "allowed": [{ "kind": "site" }], "answered": [] }),
        ));
        assert!(sites(&listed).is_empty(), "taken back");
        hear(map_only());
        hear(Err(launcher::Error::Refused("unknown request".into())));
        assert!(sites(&listed).is_empty(), "an older launcher");
        // The switch to another server.
        hear(map_only());
        clear();
        assert!(!holds() && sites(&listed).is_empty());
    }
}
