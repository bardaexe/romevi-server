// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each running resource costs, as the console and the owner's panel show it: its script
//! time, memory, events, bytes, database calls and timers, worked out anew every [`WINDOW`] or more
//! from the counts the script runtime keeps (`romevi_script::figures`). Every resource's scripts
//! run on one thread, so their times add up to how busy that thread is.

use romevi_script::figures::Totals;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

/// The least real time a figure is measured over: shorter, a single slow call would swing it.
pub(super) const WINDOW: Duration = Duration::from_secs(2);

/// Every running resource's figures at one moment.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Figures {
    /// What the figures a second are measured over, in seconds; 0 before the first are there.
    pub seconds: f64,
    /// The turns of the resources' thread in that time.
    pub turns: u64,
    /// By name.
    pub resources: Vec<ResourceFigures>,
}

/// One resource's figures. A resource that started since the last look is not listed yet.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceFigures {
    pub name: String,
    /// Microseconds its scripts ran per second of real time.
    pub script_micros_per_second: u64,
    /// The same per turn of the resources' thread, on average, and in the longest turn.
    pub turn_average_micros: u64,
    pub turn_longest_micros: u64,
    /// What its state holds, and the most it may.
    pub memory_bytes: u64,
    pub memory_limit_bytes: u64,
    /// Events and other hooks its handlers were called for, and events it emitted.
    pub events_in_per_second: f64,
    pub events_out_per_second: f64,
    /// Bytes to and from players' games for its pages, natives and in-game functions.
    pub sent_bytes_per_second: u64,
    pub received_bytes_per_second: u64,
    pub database_calls_per_second: f64,
    pub database_micros_per_second: u64,
    /// Timers set, and threads that wait, now.
    pub timers: usize,
    pub waiting_threads: usize,
    /// Since it started.
    pub total: TotalFigures,
}

/// A resource's counts since it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotalFigures {
    pub script_micros: u64,
    pub events_in: u64,
    pub events_out: u64,
    pub sent_bytes: u64,
    pub received_bytes: u64,
    pub database_calls: u64,
    pub database_micros: u64,
}

impl Figures {
    /// The figures of resource `name`, once it has some.
    pub fn of(&self, name: &str) -> Option<&ResourceFigures> {
        self.resources.iter().find(|figures| figures.name == name)
    }
}

/// The counts at the last look, and the turns since.
#[derive(Default)]
pub(super) struct Meter {
    sample: Option<(Instant, BTreeMap<String, Totals>)>,
    turns: u64,
    /// The figures as last published.
    pub(super) last: Arc<Figures>,
}

impl Meter {
    /// The resources' thread did one turn.
    pub(super) fn turned(&mut self) {
        self.turns += 1;
    }

    /// Whether it is time for new figures at `now`: the first look, or [`WINDOW`] after the last.
    pub(super) fn due(&self, now: Instant) -> bool {
        self.sample
            .as_ref()
            .is_none_or(|(at, _)| now.saturating_duration_since(*at) >= WINDOW)
    }

    /// The counts read at `now`: the figures since the last look, none at the first. A resource
    /// that was not running then (or started again since) has none yet.
    pub(super) fn look(
        &mut self,
        now: Instant,
        totals: BTreeMap<String, Totals>,
    ) -> Option<Figures> {
        let turns = std::mem::take(&mut self.turns);
        let (at, before) = self.sample.replace((now, totals.clone()))?;
        let over = now.saturating_duration_since(at);
        let resources = totals
            .into_iter()
            .filter_map(|(name, total)| {
                let earlier = before
                    .get(&name)
                    .filter(|earlier| earlier.script <= total.script)?;
                Some(figures(name, (earlier, &total), over, turns))
            })
            .collect();
        Some(Figures {
            seconds: rounded(over.as_secs_f64()),
            turns,
            resources,
        })
    }
}

/// What resource `name` did between two looks, `over` apart with `turns` turns.
fn figures(
    name: String,
    (before, now): (&Totals, &Totals),
    over: Duration,
    turns: u64,
) -> ResourceFigures {
    let ran = micros(now.script.saturating_sub(before.script));
    let database = micros(now.database.saturating_sub(before.database));
    let since = |count: fn(&Totals) -> u64| count(now).saturating_sub(count(before));
    ResourceFigures {
        name,
        script_micros_per_second: per_second(ran, over),
        turn_average_micros: ran / turns.max(1),
        turn_longest_micros: micros(now.longest_turn),
        memory_bytes: now.memory as u64,
        memory_limit_bytes: romevi_script::MEMORY_LIMIT as u64,
        events_in_per_second: rate(since(|totals| totals.events_in), over),
        events_out_per_second: rate(since(|totals| totals.events_out), over),
        sent_bytes_per_second: per_second(since(|totals| totals.sent), over),
        received_bytes_per_second: per_second(since(|totals| totals.received), over),
        database_calls_per_second: rate(since(|totals| totals.database_calls), over),
        database_micros_per_second: per_second(database, over),
        timers: now.timers,
        waiting_threads: now.waiting_threads,
        total: TotalFigures {
            script_micros: micros(now.script),
            events_in: now.events_in,
            events_out: now.events_out,
            sent_bytes: now.sent,
            received_bytes: now.received,
            database_calls: now.database_calls,
            database_micros: micros(now.database),
        },
    }
}

fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

/// `count` within `over`, as a whole number a second.
fn per_second(count: u64, over: Duration) -> u64 {
    let nanos = over.as_nanos().max(1);
    let each = u128::from(count) * Duration::from_secs(1).as_nanos() / nanos;
    u64::try_from(each).unwrap_or(u64::MAX)
}

/// `count` within `over`, a second, for counts that may be below one.
#[allow(
    clippy::cast_precision_loss,
    reason = "past 2^53 the last digits do not matter"
)]
fn rate(count: u64, over: Duration) -> f64 {
    rounded(count as f64 / over.as_secs_f64().max(f64::EPSILON))
}

/// Two places after the point are enough to look at.
fn rounded(value: f64) -> f64 {
    const PLACES: f64 = 100.0;
    (value * PLACES).round() / PLACES
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ran(ms: u64) -> Totals {
        Totals {
            script: Duration::from_millis(ms),
            ..Totals::default()
        }
    }

    fn totals(pairs: &[(&str, Totals)]) -> BTreeMap<String, Totals> {
        pairs
            .iter()
            .map(|(name, totals)| ((*name).to_owned(), *totals))
            .collect()
    }

    #[test]
    fn a_figure_comes_once_a_window_has_passed() {
        let start = Instant::now();
        let mut meter = Meter::default();
        assert!(meter.due(start));
        assert_eq!(meter.look(start, totals(&[("chat", ran(10))])), None);
        assert!(!meter.due(start + WINDOW / 2), "too soon");
        assert!(meter.due(start + WINDOW));
        for _ in 0..400 {
            meter.turned();
        }
        let later = Totals {
            longest_turn: Duration::from_millis(3),
            memory: 5000,
            events_in: 6,
            sent: 4096,
            database_calls: 1,
            database: Duration::from_millis(2),
            timers: 2,
            ..ran(50)
        };
        let figures = meter
            .look(start + WINDOW * 2, totals(&[("chat", later)]))
            .unwrap();
        assert_eq!((figures.seconds, figures.turns), (4.0, 400));
        let chat = figures.of("chat").unwrap();
        // 40 ms over 4 s and 400 turns.
        assert_eq!(chat.script_micros_per_second, 10_000);
        assert_eq!(chat.turn_average_micros, 100);
        assert_eq!(chat.turn_longest_micros, 3_000);
        assert_eq!(chat.memory_bytes, 5000);
        assert_eq!(chat.events_in_per_second, 1.5);
        assert_eq!(chat.sent_bytes_per_second, 1024);
        assert_eq!(chat.database_calls_per_second, 0.25);
        assert_eq!(chat.database_micros_per_second, 500);
        assert_eq!((chat.timers, chat.total.script_micros), (2, 50_000));
    }

    #[test]
    fn a_resource_new_or_restarted_since_the_last_look_waits_for_the_next() {
        let start = Instant::now();
        let mut meter = Meter::default();
        meter.look(start, totals(&[("chat", ran(500))]));
        let figures = meter
            .look(
                start + WINDOW,
                totals(&[("chat", ran(3)), ("race", ran(4))]),
            )
            .unwrap();
        assert!(figures.resources.is_empty());
        let figures = meter
            .look(
                start + WINDOW * 2,
                totals(&[("chat", ran(5)), ("race", ran(4))]),
            )
            .unwrap();
        assert_eq!(figures.of("chat").unwrap().script_micros_per_second, 1_000);
        assert_eq!(figures.of("race").unwrap().script_micros_per_second, 0);
    }

    #[test]
    fn the_panel_reads_the_names_it_was_promised() {
        let figures = Figures {
            seconds: 2.0,
            turns: 1,
            resources: vec![ResourceFigures::default()],
        };
        let json = serde_json::to_value(&figures).unwrap();
        let one = json["resources"][0].as_object().unwrap();
        for name in [
            "name",
            "scriptMicrosPerSecond",
            "turnAverageMicros",
            "turnLongestMicros",
            "memoryBytes",
            "memoryLimitBytes",
            "eventsInPerSecond",
            "eventsOutPerSecond",
            "sentBytesPerSecond",
            "receivedBytesPerSecond",
            "databaseCallsPerSecond",
            "databaseMicrosPerSecond",
            "timers",
            "waitingThreads",
            "total",
        ] {
            assert!(one.contains_key(name), "{name}");
        }
    }
}
