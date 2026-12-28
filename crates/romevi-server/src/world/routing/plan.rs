// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A bucket's weather plan: weathers one after another, each for some game hours on the bucket's
//! own clock, so a frozen clock holds it and a faster one runs it faster. The plan only counts;
//! the bucket changes its weather when a step falls due, and the time is passed in.
use std::time::Instant;

use super::clock::Clock;

/// The most steps one plan has: two days of hourly weather.
pub(crate) const MAX_PLAN_STEPS: usize = 48;
/// The most game hours one plan lasts in all: a game week.
pub(crate) const MAX_PLAN_HOURS: f64 = 168.0;
/// Game seconds in a game hour.
const HOUR_SECONDS: f64 = 3600.0;

/// Why a plan is refused: too many steps.
pub(crate) const TOO_MANY_STEPS: &str = "a weather plan has at most 48 steps";
/// Why a plan is refused: a step's hours not above 0.
pub(crate) const BAD_HOURS: &str = "a weather plan's step lasts more than 0 game hours";
/// Why a plan is refused: longer than a game week.
pub(crate) const TOO_LONG: &str = "a weather plan lasts at most 168 game hours in all";

/// One step of a plan: a weather (the game's key) and how many game hours it lasts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Step {
    pub weather: u32,
    pub hours: f64,
}

/// One entry of a forecast: a weather, in how many game hours it starts (0 for the one now), and
/// for how many game hours it lasts; none for a weather that stays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Outlook {
    pub weather: u32,
    pub starts_in: f64,
    pub hours: Option<f64>,
}

/// A plan under way: its steps, the game seconds it ran by `since`, and the step whose weather
/// the bucket has.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    steps: Vec<Step>,
    ran: f64,
    since: Instant,
    current: usize,
}

impl Plan {
    /// A plan of `steps` that starts at `now` with the first: none for no steps; refused for more
    /// than [`MAX_PLAN_STEPS`], a step of no hours or more than [`MAX_PLAN_HOURS`] in all.
    pub(crate) fn new(steps: Vec<Step>, now: Instant) -> Result<Option<Self>, &'static str> {
        if steps.is_empty() {
            return Ok(None);
        }
        if steps.len() > MAX_PLAN_STEPS {
            return Err(TOO_MANY_STEPS);
        }
        if steps
            .iter()
            .any(|step| !(step.hours.is_finite() && step.hours > 0.0))
        {
            return Err(BAD_HOURS);
        }
        if steps.iter().map(|step| step.hours).sum::<f64>() > MAX_PLAN_HOURS {
            return Err(TOO_LONG);
        }
        Ok(Some(Self {
            steps,
            ran: 0.0,
            since: now,
            current: 0,
        }))
    }

    /// The weather of the first step: what the bucket changes to when the plan starts.
    pub(super) fn first(&self) -> u32 {
        self.steps[0].weather
    }

    /// Bank what ran by `now` on `clock` as it is: called before every change of the clock, so
    /// what ran before counts at the old speed (or not at all while it was frozen).
    pub(super) fn read_again(&mut self, clock: &Clock, now: Instant) {
        self.ran = self.ran_at(clock, now);
        self.since = now;
    }

    /// The weather to change to at `now`, when a step's hours are over and the bucket has not
    /// changed to the next one yet: the latest step's when several are.
    pub(super) fn due(&mut self, clock: &Clock, now: Instant) -> Option<u32> {
        let (step, _) = self.position(self.ran_at(clock, now));
        let step = step.min(self.steps.len() - 1);
        (step != self.current).then(|| {
            self.current = step;
            self.steps[step].weather
        })
    }

    /// Whether every step's hours are over at `now`: the last weather stays, and the plan ends.
    pub(super) fn over(&self, clock: &Clock, now: Instant) -> bool {
        self.position(self.ran_at(clock, now)).0 == self.steps.len()
    }

    /// What comes at `now`, for `ahead` game hours (none: the whole plan): the weather now with
    /// what is left of it, then each step after it that starts within `ahead`. Once every step
    /// is over, the last weather, which stays.
    pub(super) fn forecast(&self, clock: &Clock, now: Instant, ahead: Option<f64>) -> Vec<Outlook> {
        let (step, into) = self.position(self.ran_at(clock, now));
        let Some(current) = self.steps.get(step) else {
            let last = self.steps[self.steps.len() - 1];
            return vec![Outlook {
                weather: last.weather,
                starts_in: 0.0,
                hours: None,
            }];
        };
        let mut starts_in = current.hours - into / HOUR_SECONDS;
        let mut forecast = vec![Outlook {
            weather: current.weather,
            starts_in: 0.0,
            hours: Some(starts_in),
        }];
        for next in &self.steps[step + 1..] {
            if ahead.is_some_and(|ahead| starts_in >= ahead) {
                break;
            }
            forecast.push(Outlook {
                weather: next.weather,
                starts_in,
                hours: Some(next.hours),
            });
            starts_in += next.hours;
        }
        forecast
    }

    /// The game seconds the plan ran by `now`.
    fn ran_at(&self, clock: &Clock, now: Instant) -> f64 {
        self.ran + clock.ran(self.since, now)
    }

    /// The step under way after `ran` game seconds, and the game seconds into it; the number of
    /// steps once every one is over.
    fn position(&self, ran: f64) -> (usize, f64) {
        let mut into = ran;
        for (index, step) in self.steps.iter().enumerate() {
            let seconds = step.hours * HOUR_SECONDS;
            if into < seconds {
                return (index, into);
            }
            into -= seconds;
        }
        (self.steps.len(), into)
    }
}

#[cfg(test)]
mod tests;
