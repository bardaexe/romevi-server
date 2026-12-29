// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Stopping and restarting the running server: at once, after a wait the players hear of, or
//! every day at the times the owner plans (`restarts.at`). Without a keeper beside it the server
//! could not come back, so neither is done then.
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, NaiveTime, TimeDelta};
use serde_json::{Value, json};

use crate::app::Hub;
use crate::app::hub::wall_clock;
use crate::panel::order::{Order, Outcome, Refusal};
use crate::panel::settings::Restarts;

/// What comes after the server closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    /// The keeper starts it again.
    Again,
    /// It stays down until an order starts it.
    Down,
}

/// Closes the server for the reason given and ends the process.
pub type Close = Arc<dyn Fn(After, &str) + Send + Sync>;

/// How often the plans are looked at.
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// The shortest wait: the answer to the order that asked goes out first.
const SHORTEST_WAIT: Duration = Duration::from_secs(2);
/// The longest wait an order may ask for.
const LONGEST_WAIT: Duration = Duration::from_secs(24 * 60 * 60);
/// A planned restart is taken up at least this long before its time.
const TAKEN_UP: TimeDelta = TimeDelta::seconds(5);
const SECONDS_PER_MINUTE: u64 = 60;
/// How long before the end the players hear of it, in seconds.
const TOLD_AT: [u64; 9] = [3600, 1800, 900, 600, 300, 180, 60, 30, 10];

/// A stop or a restart on its way.
struct Plan {
    due: Instant,
    after: After,
    /// Shown to the players and kept in the log; may be empty.
    why: String,
    /// The one of `restarts.at` it is, when it is one.
    time: Option<DateTime<Local>>,
    /// The seconds left at which the players were told last.
    told: Option<u64>,
}

/// The server's own switch.
pub(crate) struct Power {
    hub: Weak<Hub>,
    restarts: Restarts,
    kept: bool,
    close: Close,
    plan: Mutex<Option<Plan>>,
    /// The planned time someone cancelled: not taken up again.
    cancelled: Mutex<Option<DateTime<Local>>>,
}

impl Power {
    pub(super) fn new(hub: Weak<Hub>, restarts: Restarts, kept: bool, close: Close) -> Arc<Self> {
        Arc::new(Self {
            hub,
            restarts,
            kept,
            close,
            plan: Mutex::default(),
            cancelled: Mutex::default(),
        })
    }

    pub(super) fn kept(&self) -> bool {
        self.kept
    }

    /// Carries the plans out from now on, until the server is dropped.
    pub(super) fn watch(this: &Arc<Self>) -> std::io::Result<()> {
        if !this.kept && !this.restarts.at.is_empty() {
            warn!(
                "server",
                "restarts.at is left out: nothing runs beside this server that could start it again"
            );
        }
        let power = Arc::clone(this);
        thread::Builder::new()
            .name("romevi-power".into())
            .spawn(move || {
                while power.hub.strong_count() > 0 {
                    power.step(Instant::now(), Local::now());
                    thread::sleep(LOOK_EVERY);
                }
            })
            .map(|_| ())
    }

    fn step(&self, now: Instant, clock: DateTime<Local>) {
        self.take_up(now, clock);
        let mut held = self.held();
        let Some(plan) = held.as_mut() else { return };
        let left = plan.due.saturating_duration_since(now).as_secs();
        if now >= plan.due {
            let (after, why) = (plan.after, plan.why.clone());
            drop(held);
            let why = if why.is_empty() { "planned" } else { &why };
            return (self.close)(after, why);
        }
        // Once for each mark passed; the first one said is the one just reached.
        let mark = TOLD_AT.into_iter().rev().find(|mark| left <= *mark);
        let Some(mark) = mark.filter(|mark| plan.told.is_none_or(|told| *mark < told)) else {
            return;
        };
        plan.told = Some(mark);
        let words = words(plan.after, left, &plan.why);
        drop(held);
        info!("server", "{words}");
        if let Some(hub) = self.hub.upgrade() {
            hub.tell(None, "Server", &words);
        }
    }

    /// Plans the next of `restarts.at` once its first warning is due.
    fn take_up(&self, now: Instant, clock: DateTime<Local>) {
        if !self.kept || self.held().is_some() {
            return;
        }
        let ahead = TimeDelta::minutes(i64::from(self.restarts.warn_minutes)).max(TAKEN_UP);
        let Some(time) = next(&self.restarts.at, clock).filter(|time| *time - clock <= ahead)
        else {
            return;
        };
        let cancelled = self.cancelled.lock().unwrap_or_else(|e| e.into_inner());
        if *cancelled == Some(time) {
            return;
        }
        drop(cancelled);
        *self.held() = Some(Plan {
            due: now + (time - clock).to_std().unwrap_or_default(),
            after: After::Again,
            why: String::new(),
            time: Some(time),
            told: None,
        });
    }

    fn held(&self) -> MutexGuard<'_, Option<Plan>> {
        self.plan.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The stop or restart on its way, for the page.
    pub(super) fn planned(&self) -> Option<Value> {
        let held = self.held();
        let plan = held.as_ref()?;
        let left = plan.due.saturating_duration_since(Instant::now()).as_secs();
        Some(json!({
            "at": wall_clock() + left,
            "again": plan.after == After::Again,
            "reason": plan.why,
            "planned": plan.time.is_some(),
        }))
    }

    /// The next of `restarts.at` that will be carried out, in Unix seconds.
    pub(super) fn next_restart(&self, clock: DateTime<Local>) -> Option<i64> {
        if !self.kept {
            return None;
        }
        let cancelled = *self.cancelled.lock().unwrap_or_else(|e| e.into_inner());
        let time = next(&self.restarts.at, clock)?;
        let time = match cancelled == Some(time) {
            true => next(&self.restarts.at, time)?,
            false => time,
        };
        Some(time.timestamp())
    }

    pub(super) fn answer(&self, order: &Order) -> Outcome {
        match order.kind.as_str() {
            "power.restart" => self.order(order, After::Again),
            "power.stop" => self.order(order, After::Down),
            "power.cancel" => self.cancel(&order.by.name),
            "power.start" => Err(Refusal::failed("the server runs already")),
            _ => Err(Refusal::unavailable(
                "only the process beside the server can do that, and none runs",
            )),
        }
    }

    fn order(&self, order: &Order, after: After) -> Outcome {
        if !self.kept {
            return Err(Refusal::unavailable(
                "nothing runs beside this server that could start it again; restart it on its machine once",
            ));
        }
        let wait = Duration::from_secs(order.args["seconds"].as_u64().unwrap_or(0));
        if wait > LONGEST_WAIT {
            return Err(Refusal::bad("a restart is at most a day away"));
        }
        let why = order.args["reason"].as_str().unwrap_or_default().trim();
        if why.contains(char::is_control) {
            return Err(Refusal::bad("a reason is one line"));
        }
        let what = match after {
            After::Again => "a restart",
            After::Down => "a stop",
        };
        info!(
            "admin",
            "{} asked for {what} from the portal", order.by.name
        );
        *self.held() = Some(Plan {
            due: Instant::now() + wait.max(SHORTEST_WAIT),
            after,
            why: why.to_owned(),
            time: None,
            told: None,
        });
        Ok(json!({ "restart": self.planned() }))
    }

    fn cancel(&self, who: &str) -> Outcome {
        let Some(plan) = self.held().take() else {
            return Err(Refusal::missing("nothing is planned now"));
        };
        *self.cancelled.lock().unwrap_or_else(|e| e.into_inner()) = plan.time;
        info!("admin", "{who} cancelled the planned stop or restart");
        if let (Some(hub), true) = (self.hub.upgrade(), plan.told.is_some()) {
            hub.tell(
                None,
                "Server",
                "The server stays up: the restart was cancelled.",
            );
        }
        Ok(json!({}))
    }
}

/// The first of the times of day `at` (minutes since midnight) after `clock`.
fn next(at: &[u32], clock: DateTime<Local>) -> Option<DateTime<Local>> {
    let day = clock.date_naive();
    let minutes = |minute: &u32| minute * SECONDS_PER_MINUTE as u32;
    [Some(day), day.succ_opt()]
        .into_iter()
        .flatten()
        .flat_map(|day| {
            at.iter().filter_map(move |minute| {
                let time = NaiveTime::from_num_seconds_from_midnight_opt(minutes(minute), 0)?;
                // A time the clock jumps over that day is left out.
                day.and_time(time).and_local_timezone(Local).earliest()
            })
        })
        .filter(|time| *time > clock)
        .min()
}

/// What the players read `left` seconds before the end.
fn words(after: After, left: u64, why: &str) -> String {
    let what = match after {
        After::Again => "restarts",
        After::Down => "closes",
    };
    let minutes = left.div_ceil(SECONDS_PER_MINUTE);
    let time = match (left, minutes) {
        (0..SECONDS_PER_MINUTE, _) => format!("{left} seconds"),
        (_, 1) => "1 minute".to_owned(),
        _ => format!("{minutes} minutes"),
    };
    match why.is_empty() {
        true => format!("The server {what} in {time}."),
        false => format!("The server {what} in {time}: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn clock(hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 1, 15, hour, minute, 0)
            .unwrap()
    }

    fn power(at: &[u32], kept: bool) -> (Arc<Power>, Arc<Mutex<Vec<After>>>) {
        let closed: Arc<Mutex<Vec<After>>> = Arc::default();
        let kept_by = Arc::clone(&closed);
        let restarts = Restarts {
            at: at.to_vec(),
            warn_minutes: 15,
        };
        let close: Close = Arc::new(move |after, _: &str| kept_by.lock().unwrap().push(after));
        (Power::new(Weak::new(), restarts, kept, close), closed)
    }

    #[test]
    fn the_next_time_is_later_today_or_tomorrow() {
        let at = [5 * 60, 17 * 60 + 30];
        assert_eq!(next(&at, clock(4, 0)), Some(clock(5, 0)));
        assert_eq!(next(&at, clock(5, 0)), Some(clock(17, 30)));
        let tomorrow = Local.with_ymd_and_hms(2026, 1, 16, 5, 0, 0).unwrap();
        assert_eq!(next(&at, clock(18, 0)), Some(tomorrow));
        assert_eq!(next(&[], clock(18, 0)), None);
    }

    #[test]
    fn a_planned_restart_is_taken_up_told_and_carried_out() {
        let (power, closed) = power(&[5 * 60], true);
        let now = Instant::now();
        power.step(now, clock(4, 30));
        assert!(power.planned().is_none());
        power.step(now, clock(4, 45));
        assert_eq!(power.held().as_ref().unwrap().told, Some(900));
        power.step(now + Duration::from_secs(15 * 60), clock(5, 0));
        assert_eq!(*closed.lock().unwrap(), [After::Again]);
        let evening = clock(23, 0);
        assert!(power.next_restart(evening) > Some(evening.timestamp()));
    }

    #[test]
    fn a_cancelled_restart_is_not_taken_up_again() {
        let (power, closed) = power(&[5 * 60], true);
        let now = Instant::now();
        power.step(now, clock(4, 50));
        assert!(power.cancel("Ana").is_ok());
        power.step(now, clock(4, 51));
        assert!(power.planned().is_none() && closed.lock().unwrap().is_empty());
        assert!(power.cancel("Ana").is_err());
        let tomorrow = Local.with_ymd_and_hms(2026, 1, 16, 5, 0, 0).unwrap();
        assert_eq!(power.next_restart(clock(4, 52)), Some(tomorrow.timestamp()));
    }

    #[test]
    fn a_server_nobody_keeps_plans_nothing() {
        let (power, _) = power(&[5 * 60], false);
        power.step(Instant::now(), clock(4, 50));
        assert!(power.planned().is_none() && power.next_restart(clock(4, 50)).is_none());
    }

    #[test]
    fn the_players_read_how_long_and_why() {
        assert_eq!(
            words(After::Again, 300, ""),
            "The server restarts in 5 minutes."
        );
        assert_eq!(
            words(After::Again, 60, ""),
            "The server restarts in 1 minute."
        );
        assert_eq!(
            words(After::Down, 30, "a new map"),
            "The server closes in 30 seconds: a new map"
        );
    }
}
