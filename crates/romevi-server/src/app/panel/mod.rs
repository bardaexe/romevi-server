// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's panel on the running server (`crate::panel` has the link and what the keeper
//! shares): the orders that need the live server, the planned restarts and the hourly figures.
mod backups;
mod figures;
mod memory;
mod parts;
mod players;
mod power;
mod resources;
mod start;

#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;

use serde_json::{Value, json};

pub(crate) use crate::panel::folder::changed_here_only;
pub use parts::{Console, Ran};
pub use power::{After, Close};
pub use start::PanelOptions;

use crate::app::Hub;
use crate::panel::desk::Desk;
use crate::panel::link::Takes;
use crate::panel::order::{Order, Outcome, Refusal};
use parts::Parts;
use power::Power;

const NANOS_PER_MILLI: f64 = 1e6;
/// Two looks at the syncs' cost closer than this give the figure of the look before.
const MEASURED_FOR: std::time::Duration = std::time::Duration::from_secs(5);

/// The running server as the portal's orders see it.
pub(crate) struct Panel {
    hub: Weak<Hub>,
    desk: Desk,
    parts: Parts,
    power: Arc<Power>,
    pace: Mutex<Pace>,
}

/// What answering the games cost at the last look.
struct Pace {
    at: Instant,
    syncs: u64,
    nanos: u64,
    /// Milliseconds one answer took on average.
    average_ms: Option<f64>,
}

impl Takes for Panel {
    fn part(&self) -> &'static str {
        "server"
    }

    fn state(&self) -> Option<Value> {
        let hub = self.hub.upgrade()?;
        let now = Instant::now();
        let info = hub.public_info().ok()?;
        let resources = hub.console.read().map_or(0, |catalog| {
            let running =
                |one: &&super::catalog::ResourceState| one.state == super::catalog::State::Running;
            catalog.resources.iter().filter(running).count()
        });
        Some(json!({
            "name": info.name,
            "players": info.players,
            "max_players": info.capacity,
            "uptime_seconds": hub.started.elapsed().as_secs(),
            "build": crate::update::ThisBuild::current().build,
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": info.protocol,
            "answer_ms": self.answer_ms(&hub),
            "script_share": hub.load.scripts.share(now),
            "memory_bytes": memory::in_use(),
            "resources": resources,
            "kept": self.power.kept(),
            "restart": self.power.planned(),
            "next_restart": self.power.next_restart(chrono::Local::now()),
            "has": self.parts.names(),
        }))
    }

    fn carry_out(&self, order: &Order) -> Outcome {
        if let Some(outcome) = self.desk.answer(order) {
            return outcome;
        }
        let hub = self
            .hub
            .upgrade()
            .ok_or_else(|| Refusal::failed("the server is stopping"))?;
        match order.kind.split_once('.').unwrap_or_default().0 {
            "players" => players::answer(&hub, order),
            "resources" | "profiler" => resources::answer(&hub, &self.parts, order),
            "backups" => backups::answer(&self.parts, order),
            "power" => self.power.answer(order),
            "console" if order.kind == "console.run" => self.run(order),
            _ => Err(Refusal::unavailable("this server does not know that order")),
        }
    }
}

impl Panel {
    /// A console line.
    fn run(&self, order: &Order) -> Outcome {
        let Some(console) = &self.parts.console else {
            return Err(parts::not_here("commands from the portal"));
        };
        let ran = console.run(&order.by.name, order.text("line")?);
        Ok(json!({ "ok": ran.ok, "lines": ran.lines }))
    }

    /// How long one answer to a game took lately, in milliseconds; none while nobody plays.
    fn answer_ms(&self, hub: &Hub) -> Option<f64> {
        let mut pace = self.pace.lock().unwrap_or_else(|e| e.into_inner());
        if pace.at.elapsed() < MEASURED_FOR {
            return pace.average_ms;
        }
        let [syncs, nanos, ..] = hub.load.read();
        let answered = syncs.saturating_sub(pace.syncs);
        let average_ms = (answered > 0)
            .then(|| nanos.saturating_sub(pace.nanos) as f64 / answered as f64 / NANOS_PER_MILLI);
        *pace = Pace {
            at: Instant::now(),
            syncs,
            nanos,
            average_ms,
        };
        average_ms
    }
}
