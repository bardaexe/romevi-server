// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a copy shows of its driver's car beside its motion (engine, lights, indicators, siren,
//! horn, doors): what was last written to it, what changed, when the horn is sounded again, and
//! the words for the log. Pure; the game side is [`super::lights`].

use std::time::{Duration, Instant};

use romevi_session::entity::{door, status};

/// How often everything a copy shows is written again although nothing changed: the game puts
/// some of it back by itself (headlights at night, indicators after a turn).
pub(super) const REWRITE_EVERY: Duration = Duration::from_secs(1);
/// How long one sounding of a copy's horn lasts, in milliseconds...
pub(super) const HORN_SLICE_MS: i32 = 300;
/// ...and how often it is sounded again while the driver holds it: before the last one ends.
pub(super) const HORN_AGAIN: Duration = Duration::from_millis(250);

/// The flags written again every [`REWRITE_EVERY`]: those the game puts back by itself. The
/// engine and the siren (its sound too) are written only when they change (written again, a
/// siren starts over).
const REWRITTEN: u16 = status::LIGHTS | status::HIGH_BEAMS | status::HAZARD;

/// The flags whose change is worth a line in the log at once (brake lights change all the
/// time while driving: they are counted instead).
const WORTH_A_LINE: u16 = status::SHOWN & !status::BRAKE_LIGHTS;

/// What was last written to a copy, or last read of the car this game drives.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Shown {
    /// The [`status`] flags and the doors as last written (or read); none before the first.
    pub(super) flags: Option<u16>,
    pub(super) doors: u32,
    /// When everything was last written.
    pub(super) written_at: Option<Instant>,
    /// When the horn was last sounded.
    pub(super) horn_at: Option<Instant>,
}

/// What to write this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Changes {
    /// The flags to write: those that changed (all on the first frame), and every
    /// [`REWRITE_EVERY`] those the game puts back.
    pub(super) flags: u16,
    /// The doors to open or shut.
    pub(super) doors: u32,
    /// Sound the horn (again).
    pub(super) horn: bool,
    /// Stop the horn.
    pub(super) silence: bool,
    /// Worth a line in the log: a change besides the brake lights.
    pub(super) line: bool,
    /// The brake lights came on (for the log's count).
    pub(super) braked: bool,
}

impl Shown {
    /// What to write to show `flags` and `doors` at `now`, and remember it as written.
    pub(super) fn update(&mut self, flags: u16, doors: u32, now: Instant) -> Changes {
        let due = self
            .written_at
            .is_none_or(|at| now.saturating_duration_since(at) >= REWRITE_EVERY);
        let before = self.flags;
        let changed = before.map_or(status::KNOWN, |before| before ^ flags);
        let doors_changed = if before.is_none() {
            door::KNOWN
        } else {
            self.doors ^ doors
        };
        let held = flags & status::HORN != 0;
        let horn = held
            && self
                .horn_at
                .is_none_or(|at| now.saturating_duration_since(at) >= HORN_AGAIN);
        if horn {
            self.horn_at = Some(now);
        } else if !held {
            self.horn_at = None;
        }
        let changes = Changes {
            flags: changed | if due { REWRITTEN } else { 0 },
            doors: doors_changed,
            horn,
            silence: !held && before.is_some_and(|before| before & status::HORN != 0),
            line: before.is_none_or(|_| changed & WORTH_A_LINE != 0 || doors_changed != 0),
            braked: flags & status::BRAKE_LIGHTS != 0
                && before.is_some_and(|before| before & status::BRAKE_LIGHTS == 0),
        };
        if due {
            self.written_at = Some(now);
        }
        (self.flags, self.doors) = (Some(flags), doors);
        changes
    }

    /// The game did not open or shut `doors` as the last [`Self::update`] said (a native refused
    /// while the car's model is still loading): they count as not written, so the next update
    /// writes them again.
    pub(super) fn not_written(&mut self, doors: u32) {
        self.doors ^= doors;
    }
}

/// The doors to open or shut where the server's `wanted` doors are taken up (`taken`, the doors
/// its generation names): those the game shows otherwise (`has`), and no others.
pub(super) fn doors_to_write(has: u32, wanted: u32, taken: u32) -> u32 {
    (has ^ wanted) & taken
}

/// The longest a door this game was told to open or shut is reported as told before it reads
/// so: a bound on a door's swing, not measured (in-game test QG-D1 looks at it).
pub(super) const DOOR_SWING: Duration = Duration::from_secs(2);

/// Doors this game opened or shut for the server that are still swinging: until each reads as
/// told, or [`DOOR_SWING`] has passed, the report says what the server said, so no game sees a
/// door go back while it moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct HeldDoors {
    /// The doors held, as [`door`] bits, and what each was told (open or shut).
    pub(super) doors: u32,
    pub(super) told: u32,
    /// When the latest was told.
    pub(super) since: Option<Instant>,
}

impl HeldDoors {
    /// Hold `doors`, told to be as `told` has them, from `now`.
    pub(super) fn hold(&mut self, doors: u32, told: u32, now: Instant) {
        if doors == 0 {
            return;
        }
        self.told = (self.told & !doors) | (told & doors);
        self.doors |= doors;
        self.since = Some(now);
    }

    /// The doors to report when the game shows `read` at `now`: a held door as told; a door that
    /// reads as told, or every door once the swing is over, is let go.
    pub(super) fn report(&mut self, read: u32, now: Instant) -> u32 {
        let over = self
            .since
            .is_none_or(|since| now.saturating_duration_since(since) >= DOOR_SWING);
        if over {
            *self = Self::default();
            return read;
        }
        self.doors &= read ^ self.told;
        if self.doors == 0 {
            *self = Self::default();
        }
        (read & !self.doors) | (self.told & self.doors)
    }
}

/// `flags` and `doors` in words, for the log.
pub(crate) fn describe(flags: u16, doors: u32) -> String {
    let siren = if flags & status::SIREN_MUTED != 0 {
        "siren (muted)"
    } else {
        "siren"
    };
    let mut words: Vec<&str> = [
        (status::ENGINE, "engine"),
        (status::LIGHTS, "lights"),
        (status::HIGH_BEAMS, "high beams"),
        (status::BRAKE_LIGHTS, "brake lights"),
        (status::SIREN, siren),
        (status::HORN, "horn"),
    ]
    .into_iter()
    .filter(|(bit, _)| flags & bit != 0)
    .map(|(_, word)| word)
    .collect();
    match flags & status::HAZARD {
        status::HAZARD => words.push("hazard lights"),
        status::INDICATOR_LEFT => words.push("left indicator"),
        status::INDICATOR_RIGHT => words.push("right indicator"),
        _ => {}
    }
    let shown = if words.is_empty() {
        "nothing on".to_string()
    } else {
        words.join(", ")
    };
    let open: Vec<String> = (0..door::COUNT)
        .filter(|n| doors & 1 << n != 0)
        .map(|n| n.to_string())
        .collect();
    if open.is_empty() {
        format!("{shown}; doors shut")
    } else {
        format!("{shown}; doors {} open", open.join(", "))
    }
}
