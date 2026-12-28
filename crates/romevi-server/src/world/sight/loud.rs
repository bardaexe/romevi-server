// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What is heard: a player or a ped who fired, a vehicle whose engine runs while it moves, a
//! horn, a siren that sounds or a car alarm. Each is shown to every viewer within its hearing range, cover or not: the
//! game makes the sound from the stand-in, so it must have one. The ranges are fixed, as the
//! owner decided; a resource may set a weapon's (`Fight.SetWeaponLoudness`).
//!
//! Shots come from the claims, not from the pose's shooting flag: a shot that can do damage
//! must be claimed, so a cheat cannot shoot silently. A vehicle is loud by what its game reports
//! of it now. The hold after a sighting keeps either shown a while after it fell silent.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::status;

use super::Subject;
use super::points::distance;

/// How far a shot is heard, in metres, unless a resource set its weapon's.
pub(crate) const SHOT_RANGE: f32 = 250.0;
/// How far a running engine is heard while its vehicle moves, in metres.
pub(crate) const ENGINE_RANGE: f32 = 70.0;
/// How far a horn, a siren or a car alarm is heard, in metres.
pub(crate) const HORN_RANGE: f32 = 150.0;
/// The speed above which a vehicle with its engine on is heard, in metres a second: one idling
/// at a light is quiet.
pub(crate) const ENGINE_MOVING: f32 = 1.0;
/// How long a shot counts as sounding: long enough that the next view of every game hears it at
/// any sync rate; the hold after it does the rest.
pub(crate) const SHOT_SOUNDS: Duration = Duration::from_millis(250);

/// The shots heard lately: who fired, when and how far it carries.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shots {
    fired: BTreeMap<Subject, (Instant, f32)>,
}

impl Shots {
    /// `shooter` fired at `now`, heard `range` metres.
    pub(crate) fn fired(&mut self, shooter: Subject, range: f32, now: Instant) {
        self.fired
            .retain(|_, (at, _)| now.saturating_duration_since(*at) <= SHOT_SOUNDS);
        self.fired.insert(shooter, (now, range));
    }

    /// How far `subject` is heard at `now` for a shot, if it fired lately.
    pub(crate) fn range(&self, subject: Subject, now: Instant) -> Option<f32> {
        self.fired
            .get(&subject)
            .filter(|(at, _)| now.saturating_duration_since(*at) <= SHOT_SOUNDS)
            .map(|(_, range)| *range)
    }
}

/// How far a vehicle is heard by its status `flags`, whether its `alarm` sounds and its
/// `velocity`: a horn, a siren that sounds (not one with only its lights on,
/// [`status::SIREN_MUTED`]) or an alarm, or a running engine while it moves; none when it is quiet.
pub(crate) fn vehicle(flags: u16, alarm: bool, velocity: [f32; 3]) -> Option<f32> {
    let siren = flags & status::SIREN != 0 && flags & status::SIREN_MUTED == 0;
    if alarm || siren || flags & status::HORN != 0 {
        return Some(HORN_RANGE);
    }
    let moving = distance(velocity, [0.0; 3]) > ENGINE_MOVING;
    (flags & status::ENGINE != 0 && moving).then_some(ENGINE_RANGE)
}

/// The louder of two sounds.
pub(crate) fn louder(a: Option<f32>, b: Option<f32>) -> Option<f32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::PlayerId;

    #[test]
    fn a_shot_sounds_a_moment_and_carries_its_range() {
        let start = Instant::now();
        let shooter = Subject::Player(PlayerId::new(2));
        let mut shots = Shots::default();
        shots.fired(shooter, SHOT_RANGE, start);
        assert_eq!(shots.range(shooter, start), Some(SHOT_RANGE));
        assert_eq!(shots.range(shooter, start + SHOT_SOUNDS), Some(SHOT_RANGE));
        let later = start + SHOT_SOUNDS + Duration::from_millis(1);
        assert_eq!(shots.range(shooter, later), None);
        assert_eq!(shots.range(Subject::Player(PlayerId::new(3)), start), None);
    }

    #[test]
    fn an_engine_is_heard_while_it_moves_and_a_horn_or_an_alarm_always() {
        let still = [0.0; 3];
        let driving = [8.0, 0.0, 0.0];
        assert_eq!(vehicle(status::ENGINE, false, still), None);
        assert_eq!(vehicle(status::ENGINE, false, driving), Some(ENGINE_RANGE));
        assert_eq!(
            vehicle(0, false, driving),
            None,
            "rolling with the engine off"
        );
        assert_eq!(vehicle(status::HORN, false, still), Some(HORN_RANGE));
        assert_eq!(
            vehicle(status::SIREN | status::ENGINE, false, driving),
            Some(HORN_RANGE)
        );
        assert_eq!(
            vehicle(status::SIREN | status::SIREN_MUTED, false, still),
            None,
            "a siren's lights with its sound off"
        );
        assert_eq!(vehicle(status::SIREN_MUTED, false, still), None);
        assert_eq!(
            vehicle(
                status::SIREN | status::SIREN_MUTED | status::HORN,
                false,
                still
            ),
            Some(HORN_RANGE),
            "its horn still sounds"
        );
        assert_eq!(
            vehicle(0, true, still),
            Some(HORN_RANGE),
            "a parked car's alarm"
        );
        assert_eq!(
            louder(Some(ENGINE_RANGE), Some(SHOT_RANGE)),
            Some(SHOT_RANGE)
        );
        assert_eq!(louder(None, Some(ENGINE_RANGE)), Some(ENGINE_RANGE));
    }
}
