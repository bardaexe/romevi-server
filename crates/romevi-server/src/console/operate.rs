// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The console used from elsewhere than the server's window: over RCON, from the game's chat, and
//! by the web panel. Each runs the console's own commands through here and is given what they
//! say; what they ran is written down (`app::operators`). Who may do so is the caller's to know:
//! nothing here checks a right.
use super::{
    Flow,
    commands::builtin,
    exec::{Step, step, unveiled},
};
use crate::{
    app::{Hub, catalog::State},
    log::{
        Level,
        heard::{Heard, listen},
    },
};
use std::{
    sync::{Arc, Weak, atomic::Ordering},
    time::Duration,
};

/// The longest line, in bytes, as in the game's chat.
pub const LONGEST_LINE: usize = 1023;
/// The longest name of an operator that is written down, in characters.
const LONGEST_NAME: usize = 64;
/// How long the resources have to run a line.
const RESOURCES_WITHIN: Duration = Duration::from_secs(30);

/// How somebody uses the console.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// A tool that signed in over RCON.
    Rcon,
    /// A player, from the chat.
    Game,
    /// The web panel.
    Panel,
}

impl Way {
    fn words(self) -> &'static str {
        match self {
            Way::Rcon => "over RCON",
            Way::Game => "in the game",
            Way::Panel => "in the panel",
        }
    }
}

/// Who runs a line, as it is written down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operator {
    who: String,
    way: Way,
}

impl Operator {
    /// `who` by `way`; a name is cut and cleaned, so it cannot pass for another line of the log.
    pub fn new(who: &str, way: Way) -> Self {
        let plain = |c: &char| !c.is_control();
        let who: String = who.chars().filter(plain).take(LONGEST_NAME).collect();
        Self { who, way }
    }

    /// Their name, as it is written down.
    pub fn who(&self) -> &str {
        &self.who
    }
}

/// What a line said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// It was not refused and did not fail.
    pub ok: bool,
    /// What the console would show, without colours.
    pub lines: Vec<String>,
    /// The server closes: call [`Operate::close`] once the answer is on its way.
    pub closes: bool,
}

impl Answer {
    fn refused(why: &str) -> Self {
        Self {
            ok: false,
            lines: vec![why.to_owned()],
            closes: false,
        }
    }

    fn of(ok: bool, heard: Heard) -> Self {
        let mut lines = heard.lines;
        if heard.left_out > 0 {
            lines.push(format!("{} more lines were left out", heard.left_out));
        }
        Self {
            ok: ok && !heard.failed,
            lines,
            closes: false,
        }
    }
}

/// A resource, for a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceLine {
    pub name: String,
    /// The category folders it is in (`[core]/[jobs]`).
    pub category: Option<String>,
    /// `running`, `stopped` or `failed`.
    pub state: &'static str,
    /// Why it failed.
    pub why: Option<String>,
    /// Its scripts' time per second lately, in microseconds, while it runs.
    pub script_time: Option<u64>,
}

/// The server in numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub name: String,
    pub players: usize,
    pub slots: usize,
    pub protocol: &'static str,
    pub uptime: Duration,
}

/// The console for who is elsewhere, from any thread.
#[derive(Clone)]
pub struct Operate(Weak<Hub>);

impl crate::Server {
    /// The console for who is elsewhere than the server's window.
    pub fn operate(&self) -> Operate {
        Operate::on(&self.shared)
    }
}

impl Operate {
    pub(crate) fn on(shared: &Arc<Hub>) -> Self {
        Self(Arc::downgrade(shared))
    }

    /// What the threads share, while the server runs.
    pub(super) fn hub(&self) -> Option<Arc<Hub>> {
        self.0.upgrade()
    }

    /// Runs `line` as the console does and waits for what it says, also of the resources' thread:
    /// never call it there ([`here`]).
    pub fn run(&self, by: &Operator, line: &str) -> Answer {
        let Some(shared) = self.0.upgrade() else {
            return Answer::refused("the server is closing");
        };
        let line = match checked(line) {
            Ok(line) => line,
            Err(why) => return Answer::refused(why),
        };
        write_down(&shared, by, line);
        // The console's own answers say what changed; of the log only what went wrong is added.
        let (step, heard) = listen(Level::Warn, || step(&shared, line));
        let line = match step {
            Step::Ran(flow) => return ran(&flow, heard),
            Step::ForResources(line) => line,
        };
        let Some(service) = shared.resources.get() else {
            return Answer::refused("resources are not running on this server");
        };
        match service.operate(line, RESOURCES_WITHIN) {
            Some(operated) => Answer::of(operated.ok, operated.heard),
            None => Answer::refused("the resources are busy; the log shows what comes of it"),
        }
    }

    /// Every resource, running or not, as the console last heard of them.
    pub fn resources(&self) -> Vec<ResourceLine> {
        let Some(shared) = self.0.upgrade() else {
            return Vec::new();
        };
        let catalog = shared.console.read().unwrap_or_else(|e| e.into_inner());
        let lines = catalog.resources.iter().map(|resource| {
            let (state, why) = match &resource.state {
                State::Running => ("running", None),
                State::Stopped => ("stopped", None),
                State::Failed(why) => ("failed", Some(why.clone())),
            };
            ResourceLine {
                name: resource.name.clone(),
                category: resource.category.clone(),
                state,
                why,
                script_time: resource.script_time,
            }
        });
        lines.collect()
    }

    /// The server in numbers; none once it is gone.
    pub fn status(&self) -> Option<Status> {
        let shared = self.0.upgrade()?;
        let playing = |world: &mut crate::app::Lobby| {
            let seats = world.seats.values();
            seats
                .filter(|seat| seat.left.is_none() && seat.connection != 0)
                .count()
        };
        Some(Status {
            name: shared.name(),
            players: shared.world(playing),
            slots: shared.capacity.load(Ordering::Acquire),
            protocol: romevi_session::VERSION,
            uptime: shared.started.elapsed(),
        })
    }

    /// Closes the server, after an answer that said so ([`Answer::closes`]). Returns at once.
    pub fn close(&self) {
        if let Some(shared) = self.0.upgrade() {
            close(&shared);
        }
    }
}

/// `line` when it may be run: one line, not too long.
fn checked(line: &str) -> Result<&str, &'static str> {
    let line = line.trim();
    if line.len() > LONGEST_LINE {
        return Err("that line is too long");
    }
    if line.chars().any(char::is_control) {
        return Err("a command is one line of plain text");
    }
    Ok(line)
}

fn write_down(shared: &Hub, by: &Operator, line: &str) {
    let line = unveiled(shared, line);
    let (who, way) = (&by.who, by.way.words());
    shared.operators.note(&format!("{who} ran {way}: {line}"));
}

/// The answer of a line that ran on the thread that asked.
fn ran(flow: &Flow, heard: Heard) -> Answer {
    match flow {
        Flow::Continue => Answer::of(true, heard),
        Flow::Quit => Answer {
            ok: true,
            lines: vec!["the server is closing".to_owned()],
            closes: true,
        },
    }
}

/// Runs `line`, one of the server's own commands, on the resources' thread itself, where
/// [`Operate::run`] would wait for itself: `forwarded` runs those that are the resources'.
pub(crate) fn here(
    shared: &Arc<Hub>,
    by: &Operator,
    line: &str,
    forwarded: impl FnOnce(&str) -> bool,
) -> Answer {
    let line = match checked(line) {
        Ok(line) => line,
        Err(why) => return Answer::refused(why),
    };
    write_down(shared, by, line);
    let (step, heard) = listen(Level::Warn, || step(shared, line));
    match step {
        Step::Ran(flow) => ran(&flow, heard),
        Step::ForResources(line) => {
            let (ok, heard) = listen(Level::Info, || forwarded(&line));
            Answer::of(ok, heard)
        }
    }
}

/// Closes the server from a thread of its own: closing waits for the resources, whose thread may
/// be the one that asks.
pub(crate) fn close(shared: &Hub) {
    let Some(quit) = shared.operators.quit.get().cloned() else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("romevi-quit".into())
        .spawn(move || quit("quit"));
}

/// The server's own command `line` names, by its first name; an alias counts for its command.
pub(crate) fn own_command(line: &str) -> Option<&'static str> {
    let name = line.split_whitespace().next()?;
    builtin(name).map(|command| command.name)
}

#[cfg(test)]
#[path = "operate_tests.rs"]
mod tests;
