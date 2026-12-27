// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The anti-cheat through the hub (`crate::guard`): running it here, telling it what the server
//! sees and does in `observe`. What comes back is `signals`; what resources and admins say a
//! player may do is `exemptions`. Every method is called with the world's lock let go.
mod exemptions;
mod findings;
mod observe;
mod signals;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use std::{io, thread};

use romevi_guard_api::Reply;
use romevi_guard_api::facts::Stage;
use romevi_session::PlayerId;
use romevi_session::packet::ToClient;

use crate::Server;
use crate::app::Hub;
use crate::guard::NOTICE;
use crate::guard::host::{self, Heard, Program};
use crate::guard::rates::Lane;
use crate::world::decisions::Outgoing;

/// How often exemptions are looked at for their end, and players for having left.
const TICK: Duration = Duration::from_secs(1);
/// How often the time played counts towards the flags' fading.
const PLAYED_EVERY: Duration = Duration::from_secs(60);

impl Server {
    /// Keeps the flags, and runs the anti-cheat beside the server when there is one and the owner
    /// lets flags count (`anticheat_mode`, off by default) at start. The log says which: a server
    /// without one runs on its own rules alone.
    pub fn start_anti_cheat(&self) -> io::Result<()> {
        let hub = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-flags".into())
            .spawn(move || upkeep(&hub))?;
        let server = std::env::current_exe()?;
        let Some(program) = self.shared.anti_cheat(&server) else {
            info!("server", "{NOTICE}");
            return Ok(());
        };
        info!("server", "the anti-cheat is starting");
        let (guard, hub) = (Arc::clone(&self.shared.guard), Arc::downgrade(&self.shared));
        thread::Builder::new()
            .name("romevi-guard".into())
            .spawn(move || {
                let heard = |what| {
                    if let Some(hub) = hub.upgrade() {
                        hub.guard_heard(what);
                    }
                };
                host::keep(&guard, &|| program.launch(), &heard, &|wait| {
                    thread::sleep(wait);
                });
            })?;
        Ok(())
    }
}

/// The flags' and exemptions' own thread, until the server is gone.
fn upkeep(hub: &Weak<Hub>) {
    let mut known = BTreeSet::new();
    let mut counted = Instant::now();
    loop {
        thread::sleep(TICK);
        let Some(hub) = hub.upgrade() else {
            return;
        };
        let now = Instant::now();
        hub.guard_upkeep(&mut known, now);
        let played = now.duration_since(counted);
        if played >= PLAYED_EVERY {
            counted = now;
            hub.flags_played(played);
        }
    }
}

impl Hub {
    /// What [`Server::start_anti_cheat`] starts beside `server` (this program): nothing unless the
    /// owner lets flags count.
    fn anti_cheat(&self, server: &Path) -> Option<Program> {
        self.guard_rules().live.then(|| Program::beside(server))?
    }

    /// What the anti-cheat's process said.
    fn guard_heard(&self, what: Heard) {
        match what {
            Heard::Ready => {
                info!("server", "the anti-cheat is running");
                self.guard_began();
            }
            Heard::Reply(Reply::Signal(signal)) => self.library_signal(signal),
            Heard::Reply(Reply::Watch { player, full }) => {
                self.guard.samples().watch(player, full);
            }
            Heard::Reply(Reply::Ask {
                player,
                connection,
                body,
            }) => self.guard_ask(player, connection, &body),
        }
    }

    /// An anti-cheat that knows nothing yet is told who is here and what goes on for them.
    fn guard_began(&self) {
        self.guard.samples().restart();
        let here: Vec<(PlayerId, bool)> = self.world(|world| {
            let seats = world.seats.iter().filter(|(_, seat)| seat.left.is_none());
            seats.map(|(id, seat)| (*id, seat.spawned)).collect()
        });
        for (id, spawned) in here {
            self.observe_seat(id, Stage::Joined);
            if spawned {
                self.observe_seat(id, Stage::Spawned);
            }
        }
        self.observe_held();
        let holds = self.guard.holds().everything();
        self.observe_all(holds);
    }

    /// The anti-cheat's words for a player's PC, passed on unread. Past their rate they are
    /// dropped, as the PC's own are.
    fn guard_ask(&self, player: u64, connection: u32, body: &[u8]) {
        let most = romevi_session::guard::MAX_NOTES_PER_SECOND;
        let within = self
            .guard
            .rates()
            .take(player, Lane::Asks, Instant::now(), most);
        if !within {
            return;
        }
        let packet = romevi_session::guard::wrap(body)
            .and_then(|data| ToClient::GuardAsk { data }.encode().ok());
        let Some(packet) = packet else {
            return;
        };
        let streams = self.streams.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((held, stream)) = streams.get(&PlayerId::new(player))
            && *held as u32 == connection
        {
            let _ = stream.send(Outgoing::Packets(packet));
        }
    }

    /// Exemptions whose time is over end, and what was kept for the players of `known` who have
    /// left since goes. `known` becomes the players here now.
    pub(crate) fn guard_upkeep(&self, known: &mut BTreeSet<u64>, now: Instant) {
        let ended = self.guard.holds().expire(now);
        self.observe_all(ended);
        self.observe_held();
        let here: BTreeSet<u64> =
            self.world(|world| world.seats.keys().map(|id| id.get()).collect());
        for gone in known.difference(&here) {
            self.guard.samples().left(*gone);
            self.guard.functions().left(*gone);
            self.guard.holds().left(*gone);
            self.guard.rates().left(*gone);
            self.guard.flags().forget_seat(*gone);
        }
        *known = here;
    }
}
