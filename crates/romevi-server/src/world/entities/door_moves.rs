// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A door on its way to where a resource holds it: where it is by the server's clock, said again at
//! each round of upkeep until it is there.

use std::time::{Duration, Instant};

use romevi_session::entity::Detail;
use romevi_session::held_door::{Held, Pace};

use super::Entity;

/// What a door that moves as the game moves it is given before the server takes it to be there.
const OWN_TIME: Duration = Duration::from_secs(5);

/// One way of a door, in percent open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DoorMove {
    from: f32,
    to: f32,
    begun: Instant,
    /// How long it takes; none: the game's own way.
    lasts: Option<Duration>,
}

impl DoorMove {
    fn left(&self, now: Instant) -> Duration {
        let gone = now.saturating_duration_since(self.begun);
        self.lasts.unwrap_or(OWN_TIME).saturating_sub(gone)
    }

    /// Where the door is at `now`.
    fn at(&self, now: Instant) -> f32 {
        let Some(lasts) = self.lasts.filter(|lasts| !lasts.is_zero()) else {
            return self.to;
        };
        self.to + (self.from - self.to) * self.left(now).as_secs_f32() / lasts.as_secs_f32()
    }

    /// The door as the views say it at `now`.
    fn held(&self, now: Instant) -> Held {
        let left = self.left(now);
        let pace = match self.lasts {
            _ if left.is_zero() => Pace::Rest,
            None => Pace::Own,
            Some(_) => Pace::Timed {
                from: self.at(now).round() as i8,
                left: u16::try_from(left.as_millis()).unwrap_or(u16::MAX),
            },
        };
        Held {
            open: self.to as i8,
            pace,
        }
    }
}

impl Entity {
    /// Hold this door `open` percent open from `now` on, there after `lasts` (none: as the game
    /// moves it); no `open`: opening it is each game's own again.
    pub(crate) fn hold_door(&mut self, open: Option<i8>, lasts: Option<Duration>, now: Instant) {
        let was = self.door_move.map(|way| way.at(now)).or_else(|| {
            let held = self.object()?.held?;
            Some(f32::from(held.open))
        });
        self.door_move = open.map(|open| DoorMove {
            from: was.unwrap_or(0.0),
            to: f32::from(open),
            begun: now,
            lasts,
        });
        let held = self.door_move.map(|way| way.held(now));
        self.say_door(held);
    }

    /// A door on its way is said again, where it is at `now`; one that is there rests.
    pub(super) fn move_door(&mut self, now: Instant) {
        let Some(held) = self.door_move.map(|way| way.held(now)) else {
            return;
        };
        if held.pace == Pace::Rest {
            self.door_move = None;
        }
        self.say_door(Some(held));
    }

    fn say_door(&mut self, held: Option<Held>) {
        if let Detail::Object(object) = &mut self.detail {
            object.held = held;
        }
    }
}
