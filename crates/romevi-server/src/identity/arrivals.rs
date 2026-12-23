// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players connecting while resources decide (`Player.OnConnecting`): each arrival before their
//! seat, the resources holding them and what they are shown. Pure: the time is an argument,
//! nothing is sent or locked here (`app::arrivals` does that).
//!
//! An arrival takes no seat and no slot of `sv_maxclients` while waiting. Each resource that
//! holds lets go itself (`Allow`), and the arrival is let in when no hold is left; one refusal
//! from any resource ends the wait. What the arrival is shown is the message of the resource
//! that set one last, sent at most four times a second.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::Held;

use crate::config::{Setting, Takes, Value, place};

/// The most arrivals held at once when the owner sets nothing.
const DEFAULT_CONNECTING: u64 = 128;
/// The most `sv_connecting_max` takes: as many as the server has slots at most.
const MAX_CONNECTING: u64 = romevi_session::PLAYER_CEILING as u64;

/// The settings of connecting players.
pub(crate) const SETTINGS: &[Setting] = &[Setting::live(
    "sv_connecting_max",
    place("players", "connecting_max"),
    Takes::Whole(0, MAX_CONNECTING, ""),
    Value::Whole(DEFAULT_CONNECTING),
    module_path!(),
)];

/// The most arrivals held at once (`sv_connecting_max`), as the owner set it.
pub(crate) fn cap(convars: &BTreeMap<String, String>) -> usize {
    convars
        .get("sv_connecting_max")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value <= MAX_CONNECTING)
        .unwrap_or(DEFAULT_CONNECTING) as usize
}

/// The least time between two messages sent to one arrival: at most four a second.
pub(crate) const SHOW_GAP: Duration = Duration::from_millis(250);

/// How often the debug log names each arrival held and who holds them.
pub(crate) const REPORT_EVERY: Duration = Duration::from_secs(60);

/// Who is connecting: what their join and sign-in settled.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Newcomer {
    /// The name they will have.
    pub(crate) name: String,
    /// Their portal account's id (without `account:`), when signed in.
    pub(crate) account: Option<String>,
    /// Their profile on this server, when signed in.
    pub(crate) profile: Option<u64>,
    /// The launcher lease they joined with, bound when they take their seat.
    pub(crate) lease: Option<String>,
}

impl Newcomer {
    /// What `arrival:GetIdentifiers()` gives: `account:<id>`, then `romevi:<profile>`, as a
    /// player's.
    pub(crate) fn identifiers(&self) -> Vec<String> {
        self.account
            .iter()
            .map(|account| format!("account:{account}"))
            .chain(self.profile.map(|profile| format!("romevi:{profile}")))
            .collect()
    }
}

/// One resource's hold: what it shows, and when it set that (the latest setter's is shown).
#[derive(Clone, Debug)]
struct Hold {
    held: Held,
    set: u64,
}

/// One player connecting.
#[derive(Debug)]
pub(crate) struct Arrival {
    pub(crate) who: Newcomer,
    /// The resources holding them.
    holds: BTreeMap<String, Hold>,
    /// A resource held or refused them: the end of their wait is heard
    /// (`Player.OnConnectingEnded`).
    pub(crate) decided: bool,
    /// What they were last sent, and when.
    sent: Option<(Held, Instant)>,
    /// What they are shown changed within [`SHOW_GAP`] of the last send: sent by the next
    /// [`Arrivals::flush`] that may.
    due: bool,
}

impl Arrival {
    /// What they are shown now: the latest setter's hold.
    fn shown(&self) -> Option<&Held> {
        self.holds
            .values()
            .max_by_key(|hold| hold.set)
            .map(|hold| &hold.held)
    }

    /// The resources holding them.
    pub(crate) fn holders(&self) -> impl Iterator<Item = &str> {
        self.holds.keys().map(String::as_str)
    }

    pub(crate) fn is_held(&self) -> bool {
        !self.holds.is_empty()
    }

    /// What to send them now, if what they are shown changed and the gap allows; otherwise it
    /// waits for [`Arrivals::flush`].
    fn offer(&mut self, now: Instant) -> Option<Held> {
        let shown = self.shown()?.clone();
        match &self.sent {
            Some((sent, _)) if *sent == shown => {
                self.due = false;
                None
            }
            Some((_, at)) if now.saturating_duration_since(*at) < SHOW_GAP => {
                self.due = true;
                None
            }
            _ => {
                self.sent = Some((shown.clone(), now));
                self.due = false;
                Some(shown)
            }
        }
    }
}

/// Why a call about an arrival did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// They are no longer waiting: let in, refused or gone.
    Gone,
    /// `sv_connecting_max` arrivals are held already.
    Full,
    /// This resource does not hold them.
    NotHolding,
}

impl Refusal {
    /// The reason word a script reads.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Refusal::Gone => "gone",
            Refusal::Full => "full",
            Refusal::NotHolding => "not-holding",
        }
    }
}

/// What a resource letting go settled.
#[derive(Debug, PartialEq)]
pub(crate) enum Allowed {
    /// Others still hold them; what they are shown now, if it is to be sent.
    Others(Option<Held>),
    /// No other hold: they are to take a seat now. The hold stays until the seat is taken
    /// (the server may be full).
    Last,
}

/// What a resource stopping did to one arrival it held.
#[derive(Debug, PartialEq)]
pub(crate) enum Released {
    /// Others still hold them; what to send, if anything.
    Others(Option<Held>),
    /// Nobody holds them any more: they are to take a seat now.
    Free,
}

/// Everyone connecting now, by arrival number (the oldest first).
#[derive(Debug, Default)]
pub(crate) struct Arrivals {
    next: u64,
    waiting: BTreeMap<u64, Arrival>,
    /// How many holds were set so far: the order of setters.
    sets: u64,
    /// When the held arrivals were last named in the log.
    reported: Option<Instant>,
}

impl Arrivals {
    /// `who` arrives: their number.
    pub(crate) fn arrive(&mut self, who: Newcomer) -> u64 {
        self.next += 1;
        self.waiting.insert(
            self.next,
            Arrival {
                who,
                holds: BTreeMap::new(),
                decided: false,
                sent: None,
                due: false,
            },
        );
        self.next
    }

    pub(crate) fn get(&self, id: u64) -> Option<&Arrival> {
        self.waiting.get(&id)
    }

    /// Everyone waiting, the oldest first.
    pub(crate) fn all(&self) -> impl Iterator<Item = (u64, &Arrival)> {
        self.waiting.iter().map(|(id, arrival)| (*id, arrival))
    }

    pub(crate) fn len(&self) -> usize {
        self.waiting.len()
    }

    /// Whether someone of this profile is waiting.
    pub(crate) fn has_profile(&self, profile: u64) -> bool {
        self.waiting
            .values()
            .any(|arrival| arrival.who.profile == Some(profile))
    }

    /// How many arrivals are held.
    fn held(&self) -> usize {
        self.waiting.values().filter(|a| a.is_held()).count()
    }

    /// `resource` holds arrival `id`, showing `held`; at most `cap` arrivals are held at once.
    /// What to send them now, if anything.
    pub(crate) fn hold(
        &mut self,
        (id, resource): (u64, &str),
        held: Held,
        cap: usize,
        now: Instant,
    ) -> Result<Option<Held>, Refusal> {
        let full = self.held() >= cap;
        let arrival = self.waiting.get_mut(&id).ok_or(Refusal::Gone)?;
        if full && !arrival.is_held() {
            return Err(Refusal::Full);
        }
        self.sets += 1;
        let set = self.sets;
        arrival
            .holds
            .insert(resource.to_owned(), Hold { held, set });
        arrival.decided = true;
        Ok(arrival.offer(now))
    }

    /// `resource`, which holds arrival `id`, shows them `held` now. What to send, if anything.
    pub(crate) fn show(
        &mut self,
        (id, resource): (u64, &str),
        held: Held,
        now: Instant,
    ) -> Result<Option<Held>, Refusal> {
        let arrival = self.waiting.get_mut(&id).ok_or(Refusal::Gone)?;
        let hold = arrival.holds.get_mut(resource).ok_or(Refusal::NotHolding)?;
        self.sets += 1;
        *hold = Hold {
            held,
            set: self.sets,
        };
        Ok(arrival.offer(now))
    }

    /// `resource` lets arrival `id` go.
    pub(crate) fn allow(
        &mut self,
        (id, resource): (u64, &str),
        now: Instant,
    ) -> Result<Allowed, Refusal> {
        let arrival = self.waiting.get_mut(&id).ok_or(Refusal::Gone)?;
        if arrival.holds.keys().all(|holder| holder == resource) {
            return Ok(Allowed::Last);
        }
        arrival.holds.remove(resource);
        Ok(Allowed::Others(arrival.offer(now)))
    }

    /// A resource decided about arrival `id` (it refused them): the end of their wait is heard.
    pub(crate) fn mark_decided(&mut self, id: u64) {
        if let Some(arrival) = self.waiting.get_mut(&id) {
            arrival.decided = true;
        }
    }

    /// Arrival `id` stops waiting (let in, refused or gone): what was kept of them.
    pub(crate) fn take(&mut self, id: u64) -> Option<Arrival> {
        self.waiting.remove(&id)
    }

    /// Resource `name` stopped: its holds go. What that did to each arrival it held.
    pub(crate) fn stopped(&mut self, name: &str, now: Instant) -> Vec<(u64, Released)> {
        let mut released = Vec::new();
        for (id, arrival) in &mut self.waiting {
            if arrival.holds.remove(name).is_none() {
                continue;
            }
            let what = if arrival.is_held() {
                Released::Others(arrival.offer(now))
            } else {
                Released::Free
            };
            released.push((*id, what));
        }
        released
    }

    /// What is due to be sent now: messages that changed within the gap.
    pub(crate) fn flush(&mut self, now: Instant) -> Vec<(u64, Held)> {
        self.waiting
            .iter_mut()
            .filter(|(_, arrival)| arrival.due)
            .filter_map(|(id, arrival)| Some((*id, arrival.offer(now)?)))
            .collect()
    }

    /// Every [`REPORT_EVERY`] while anyone is held: one line for each held arrival, naming
    /// who holds them.
    pub(crate) fn report(&mut self, now: Instant) -> Option<Vec<String>> {
        let due = self
            .reported
            .is_none_or(|at| now.saturating_duration_since(at) >= REPORT_EVERY);
        if !due || self.held() == 0 {
            return None;
        }
        self.reported = Some(now);
        let lines = self
            .waiting
            .iter()
            .filter(|(_, arrival)| arrival.is_held())
            .map(|(id, arrival)| {
                let holders: Vec<&str> = arrival.holders().collect();
                format!(
                    "{} (arrival {id}) is held by {}",
                    arrival.who.name,
                    holders.join(", ")
                )
            })
            .collect();
        Some(lines)
    }
}
