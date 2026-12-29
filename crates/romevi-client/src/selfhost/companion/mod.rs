// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A launcher for a game that another launcher started: an open one is asked for a link, and without
//! one ROME VI's own program is started beside the game and asked
//! (`crate::platform::companion`). In single player alone, and nothing of the game waits for it.

mod job;
mod older;
mod process;
mod program;
mod user;

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use romevi_abi::runtimes::{self, Runtime};

use super::family::Family;
use super::os;
use crate::platform::companion::{self, Answer, Asking, Game, Line, Next, Start, Switches};
use crate::platform::launcher::{self, Error, Link, Request};
use crate::platform::{host, self_check, settings};

/// How often what else is in the game is looked at again.
const LOOK_EVERY: Duration = Duration::from_secs(10);
/// How soon it is seen that the launcher was closed.
const LOST_IS_SEEN_WITHIN: Duration = Duration::from_secs(1);

/// How the game was started, taken before the framework set anything in it.
static STARTED_AS: OnceLock<Start> = OnceLock::new();

/// Keep how the game was started. Called first of all.
pub(super) fn remember_the_start() {
    let folder = std::env::current_dir().unwrap_or_default();
    let variables = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
    let _ = STARTED_AS.set(Start::new(os::command_line(), folder, variables));
}

/// In single player: get a link, then tell the launcher what else is in the game, for as long as the
/// game runs.
pub(super) fn run_beside(family: &'static dyn Family, runtime: &'static Runtime) {
    if host::current() != host::Role::Idle {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("romevi-companion".into())
        .spawn(move || {
            let mut link = Link::of_game().ok();
            let mut first = true;
            loop {
                let had = link.take();
                let link = had.unwrap_or_else(|| ask_for_a_link(family, runtime, first));
                tell_what_else(&link, family, runtime);
                // It was closed. The next one gives a link of its own.
                first = false;
                // SAFETY: Windows' own call, which other threads may make at the same time.
                unsafe { std::env::remove_var(companion::KEPT_LINK) };
            }
        });
    if let Err(error) = spawned {
        tracing::warn!("launcher: not asked for a link: {error}");
    }
}

fn line(family: &dyn Family, runtime: &Runtime) -> Line {
    let beside = os::program_dir().unwrap_or_default();
    let description = runtime.description;
    // A switch the program does not name is none it has.
    let has = |name: &String| runtimes::names(os::program(), name);
    let only = runtime.release.switches.only_mods_folder.clone();
    let presence = runtime.release.switches.presence_off.clone();
    let start = STARTED_AS.get().cloned().unwrap_or_default();
    Line::of(Game {
        version: program::version().unwrap_or_default(),
        runtime: companion::Runtime {
            name: runtime.name(),
            known: runtime.known,
        },
        switches: Switches {
            mods_folder: description.mods.variable.clone(),
            only_folder: only.filter(has),
            data_folder: Some(description.folders.data.clone()),
            presence_off: presence.filter(|setting| has(&setting.name)),
        },
        mods_folders: family.mods_folders(runtime, &beside),
        settings: family.settings_file(runtime, &beside),
        carry: family.carried(runtime, &beside),
        start: start.without(&description.mods.off),
        link: settings::text(companion::KEPT_LINK),
    })
}

/// Ask until a launcher gives the link. The player's key for the overlay starts one at once.
fn ask_for_a_link(family: &dyn Family, runtime: &Runtime, first: bool) -> Link {
    let line = serde_json::to_string(&line(family, runtime)).unwrap_or_default();
    let mut asking = Asking::new(first);
    let mut told = String::new();
    let mut wanted = false;
    crate::pages::social::wait_for_a_launcher();
    loop {
        let answer = user::launcher_pipe().map_or(Answer::Nobody, |pipe| user::ask(&pipe, &line));
        let next = match answer {
            Answer::Link(given) => match Link::new(given.pipe, &given.secret) {
                Ok(link) => {
                    keep(&link, &given.secret);
                    return link;
                }
                Err(_) => asking.refused(),
            },
            Answer::Refused(words) => {
                crate::pages::social::cannot_open(&words);
                if told != words {
                    tracing::warn!("launcher: it gives this game no link: {words}");
                    told = words;
                }
                asking.refused()
            }
            Answer::Nobody if wanted => asking.wanted(Instant::now()),
            Answer::Nobody => asking.nobody(Instant::now()),
        };
        wanted = crate::pages::social::wanted_within(match next {
            Next::Wait(wait) => wait,
            Next::Start(wait) => {
                start_one();
                wait
            }
        });
    }
}

fn start_one() {
    match program::start() {
        Ok(()) => tracing::info!("launcher: ROME VI was started beside the game"),
        Err(why) => {
            tracing::warn!("launcher: none is open, and none was started: {why}");
            crate::pages::social::cannot_open(&why);
        }
    }
}

/// The link is the game's: the overlay and the way to a server begin.
fn keep(link: &Link, secret: &str) {
    link.clone().attach();
    // SAFETY: Windows' own call, which other threads may make at the same time. A title that starts
    // itself again keeps the link with it.
    unsafe { std::env::set_var(companion::KEPT_LINK, secret) };
    tracing::info!("launcher: this game has a link");
    crate::attach::linked();
}

/// Tell the launcher which other mods are in the game: at once, and when it changes. Until it does not
/// answer any more.
fn tell_what_else(link: &Link, family: &dyn Family, runtime: &Runtime) {
    let mut untold = true;
    while !launcher::is_lost() {
        let changed = super::look::look(family, runtime);
        if (changed || untold)
            && let Some(report) = self_check::report()
        {
            let request = Request::SelfCheck {
                loaders: report.loaders,
                viper: report.viper,
                vise: report.vise,
            };
            match link.request(launcher::next_number(), &request) {
                Ok(_) => untold = false,
                Err(Error::Refused(why)) => {
                    tracing::info!("launcher: it does not hear of other mods ({why})");
                    while !launcher::is_lost() {
                        std::thread::sleep(LOST_IS_SEEN_WITHIN);
                    }
                    return;
                }
                // Told at the next look.
                Err(_) => untold = true,
            }
        }
        let looked = Instant::now();
        while looked.elapsed() < LOOK_EVERY && !launcher::is_lost() {
            std::thread::sleep(LOST_IS_SEEN_WITHIN);
        }
    }
}
