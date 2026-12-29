// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The hourly figures the portal draws: numbers of the server as a whole, never of a player. Each
//! run of the server keeps the sums of the hour and sends them again as they grow, so a request
//! that is lost or arrives twice changes nothing.
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::memory;
use crate::app::Hub;
use crate::app::hub::wall_clock;
use crate::panel::link::Link;
use crate::world::departures::Gone;

/// How often the server is looked at, and how often the hour so far is sent.
const LOOK_EVERY: Duration = Duration::from_secs(30);
const SEND_EVERY: Duration = Duration::from_secs(5 * 60);
/// The most hours kept while the portal does not answer.
const MOST_WAITING: usize = 48;
const SECONDS_PER_HOUR: u64 = 3600;
const NANOS_PER_MICRO: u64 = 1000;
const NANOS_PER_MILLI: u64 = 1_000_000;

/// The sums of one hour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Hour {
    /// Unix seconds at which it began, by 3600.
    hour: u64,
    /// How long the server ran in it.
    seconds: u64,
    player_seconds: u64,
    players_max: u64,
    joined: u64,
    gone: Gone,
    /// The answers to the games, and the time they took.
    answers: u64,
    answer_micros: u64,
    script_millis: u64,
    memory_max: u64,
}

/// What the server counted since it started, at one look.
#[derive(Clone, Copy, Debug, Default)]
struct Look {
    players: u64,
    joined: u64,
    gone: Gone,
    answers: u64,
    answer_nanos: u64,
    script_nanos: u64,
    memory: u64,
}

impl Look {
    fn of(hub: &Hub) -> Self {
        let [answers, answer_nanos, ..] = hub.load.read();
        let (joined, gone) = hub.world(|lobby| (lobby.next_player, lobby.departures.counted));
        Self {
            players: hub.counts.playing.load(Ordering::Acquire) as u64,
            joined,
            gone,
            answers,
            answer_nanos,
            script_nanos: hub.load.scripts.total(),
            memory: memory::in_use().unwrap_or(0),
        }
    }
}

impl Hour {
    fn begun(hour: u64) -> Self {
        Self {
            hour,
            ..Self::default()
        }
    }

    /// Adds what happened between two looks `seconds` apart.
    fn add(&mut self, before: &Look, now: &Look, seconds: u64) {
        self.seconds += seconds;
        self.player_seconds += now.players * seconds;
        self.players_max = self.players_max.max(now.players);
        self.joined += now.joined.saturating_sub(before.joined);
        self.gone = self.gone.and(now.gone.since(before.gone));
        self.answers += now.answers.saturating_sub(before.answers);
        self.answer_micros +=
            now.answer_nanos.saturating_sub(before.answer_nanos) / NANOS_PER_MICRO;
        self.script_millis +=
            now.script_nanos.saturating_sub(before.script_nanos) / NANOS_PER_MILLI;
        self.memory_max = self.memory_max.max(now.memory);
    }

    fn told(&self) -> Value {
        json!({
            "hour": self.hour,
            "seconds": self.seconds,
            "player_seconds": self.player_seconds,
            "players_max": self.players_max,
            "joined": self.joined,
            "left_quit": self.gone.left,
            "left_crashed": self.gone.crashed,
            "left_launcher": self.gone.disconnected,
            "left_lost": self.gone.lost,
            "answers": self.answers,
            "answer_micros": self.answer_micros,
            "script_millis": self.script_millis,
            "memory_max": self.memory_max,
        })
    }
}

/// Counts and sends on a thread of its own until the server is dropped.
pub(super) fn keep(hub: &Arc<Hub>, link: Link) -> std::io::Result<()> {
    let weak = Arc::downgrade(hub);
    let mut before = Look::of(hub);
    thread::Builder::new()
        .name("romevi-figures".into())
        .spawn(move || {
            let mut hour = Hour::begun(wall_clock() / SECONDS_PER_HOUR);
            let mut waiting: VecDeque<Hour> = VecDeque::new();
            let (mut looked, mut sent) = (Instant::now(), Instant::now());
            loop {
                thread::sleep(LOOK_EVERY);
                let Some(hub) = weak.upgrade() else { return };
                let now = Look::of(&hub);
                drop(hub);
                hour.add(&before, &now, looked.elapsed().as_secs());
                (before, looked) = (now, Instant::now());
                let current = wall_clock() / SECONDS_PER_HOUR;
                let over = current != hour.hour;
                if over {
                    waiting.push_back(std::mem::replace(&mut hour, Hour::begun(current)));
                    while waiting.len() > MOST_WAITING {
                        waiting.pop_front();
                    }
                }
                if over || sent.elapsed() >= SEND_EVERY {
                    sent = Instant::now();
                    send(&link, &mut waiting, &hour);
                }
            }
        })
        .map(|_| ())
}

/// Sends the hours that are over, then the one so far; those that do not arrive wait.
fn send(link: &Link, waiting: &mut VecDeque<Hour>, hour: &Hour) {
    let mut hours: Vec<Value> = waiting.iter().map(Hour::told).collect();
    hours.push(hour.told());
    if link.send_figures(hours) {
        waiting.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_hour_adds_what_happened_between_two_looks() {
        let before = Look {
            joined: 10,
            answers: 100,
            ..Look::default()
        };
        let now = Look {
            players: 3,
            joined: 14,
            answers: 160,
            answer_nanos: 6_000_000,
            memory: 50,
            ..Look::default()
        };
        let mut hour = Hour::begun(7);
        hour.add(&before, &now, 30);
        hour.add(&now, &now, 30);
        assert_eq!((hour.seconds, hour.player_seconds), (60, 180));
        assert_eq!((hour.joined, hour.players_max), (4, 3));
        assert_eq!((hour.answers, hour.answer_micros), (60, 6000));
        assert_eq!(hour.told()["memory_max"], 50);
    }
}
