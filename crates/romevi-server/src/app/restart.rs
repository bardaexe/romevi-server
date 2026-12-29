// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The whole program started again, asked on the console or by a resource the owner allows
//! `command.restart_server`. No player is told beforehand: it is a stop like any other, and
//! their games reconnect once the server is back.
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crate::Server;
use crate::app::Hub;

/// The console command, and the last part of its ACE object `command.restart_server`.
pub(crate) const RESTART_SERVER: &str = "restart_server";

/// How long the server must have run before a resource may restart it: a resource that asks
/// as it starts would else restart the server for ever.
pub(crate) const RESOURCE_RESTART_AFTER: Duration = Duration::from_secs(60);

/// How long the server goes on after it was asked: the answer to who asked, from the portal's panel
/// for example, goes out first.
const ANSWER_FIRST: Duration = Duration::from_secs(1);

/// Closes the server and runs its program again, given why (for the log); returns only when
/// the program ends.
pub type StartAgain = Arc<dyn Fn(&str) + Send + Sync>;

/// Who asks for the restart.
pub(crate) enum Asker<'a> {
    /// Who may use the server's console: on its machine, or from elsewhere with the right to.
    Console,
    /// The resource of this name, through `Command.Run`.
    Resource(&'a str),
}

impl Asker<'_> {
    /// Who asked, for the log: `on the console` or `by resource <name>`.
    fn who(&self) -> String {
        match self {
            Asker::Console => "on the console".to_owned(),
            Asker::Resource(name) => format!("by resource {name}"),
        }
    }
}

/// What the hub keeps of restarts.
#[derive(Default)]
pub(crate) struct Restarts {
    /// How the program starts again; none on a server that cannot (one embedded in a test).
    start_again: OnceLock<StartAgain>,
    /// Set by the first ask that is carried out.
    asked: AtomicBool,
}

/// Why `asker` may not restart a server that has run for `up`; none when it may.
pub(crate) fn refusal(asker: &Asker<'_>, up: Duration) -> Option<String> {
    match asker {
        Asker::Console => None,
        Asker::Resource(_) if up < RESOURCE_RESTART_AFTER => Some(format!(
            "the server has run for {} s; a resource may restart it once it has run for {} s",
            up.as_secs(),
            RESOURCE_RESTART_AFTER.as_secs()
        )),
        Asker::Resource(_) => None,
    }
}

impl Server {
    /// Gives the server the way to start its program again (`restart_server`). Only the first
    /// call counts.
    pub fn restart_with(&self, start_again: StartAgain) {
        let _ = self.shared.restarts.start_again.set(start_again);
    }
}

impl Hub {
    /// Starts the restart `asker` asked for at `now`, on a thread of its own (closing the server
    /// waits for the resources' and the console's threads, where the ask comes from); or why
    /// not.
    pub(crate) fn restart_program(&self, asker: Asker<'_>, now: Instant) -> Result<(), String> {
        let Some(start_again) = self.restarts.start_again.get().cloned() else {
            return Err("this server cannot start itself again".to_owned());
        };
        if let Some(why) = refusal(&asker, now.saturating_duration_since(self.started)) {
            return Err(why);
        }
        if self.restarts.asked.swap(true, Ordering::AcqRel) {
            return Err("the server is restarting already".to_owned());
        }
        let who = asker.who();
        warn!("server", "restarting the server: asked {who}");
        let why = format!("restart asked {who}");
        let started = thread::Builder::new()
            .name("romevi-restart".into())
            .spawn(move || {
                thread::sleep(ANSWER_FIRST);
                start_again(&why);
            });
        started.map(drop).map_err(|error| {
            self.restarts.asked.store(false, Ordering::Release);
            format!("the restart could not start: {error}")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resource_restarts_only_a_server_that_has_run_a_while() {
        let early = refusal(&Asker::Resource("shops"), Duration::from_secs(59));
        let early = early.expect("refused in the first minute");
        assert!(early.contains("59 s") && early.contains("60 s"), "{early}");
        assert_eq!(
            refusal(&Asker::Resource("shops"), RESOURCE_RESTART_AFTER),
            None
        );
        assert_eq!(refusal(&Asker::Console, Duration::ZERO), None);
    }
}
