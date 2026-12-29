// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a stand-in acts out of its player's flags, decided without the game: jumps and climbs on
//! the rising edge of their flag, reloads, melee swings, a gun's shots drawn at a limited rate
//! (no other weapon's: [`super::guns`]), crouching while its player stands crouched, and falling
//! limp while its player is down. A stand-in whose player sits in a vehicle draws only its shots.
//! While an action plays the stand-in is not walked (a walk task would end it), and while the
//! game has it limp or getting up it is given no act that would pull it out. [`super::perform`]
//! carries the acts out in the game.

use std::time::{Duration, Instant};

use romevi_session::{Gait, Transform, action};

/// The least time between two shots a stand-in draws: a weapon that fires faster is drawn at
/// this rate.
pub(super) const SHOT_EVERY: Duration = Duration::from_millis(100);
/// The most shots drawn in one frame, all stand-ins together; the others wait a frame.
pub(super) const SHOTS_PER_FRAME: usize = 3;
/// A shot this long after the last one starts a new burst (its first is told in the log).
pub(super) const BURST_GAP: Duration = Duration::from_secs(1);
/// The least time between two melee swings of a stand-in.
pub(super) const SWING_EVERY: Duration = Duration::from_millis(600);
/// How long one crouch task lasts; given again every [`DUCK_EVERY`] while its player stays down.
pub(super) const DUCK_FOR: Duration = Duration::from_millis(2500);
pub(super) const DUCK_EVERY: Duration = Duration::from_millis(2000);
/// How long a started action keeps the walk away, so it plays out.
pub(super) const JUMP_HOLD: Duration = Duration::from_millis(800);
pub(super) const CLIMB_HOLD: Duration = Duration::from_millis(1500);
pub(super) const SWING_HOLD: Duration = Duration::from_millis(700);
pub(super) const RELOAD_HOLD: Duration = Duration::from_millis(1500);

/// Where a drawn shot leaves: this far ahead of the stand-in, toward where it goes, so it never
/// starts inside the stand-in's own body.
pub(super) const MUZZLE_AHEAD: f32 = 0.6;
/// And this far above the stand-in's position, about its chest.
pub(super) const MUZZLE_HEIGHT: f32 = 0.5;
/// How far a shot with no aim point (fired from the hip) is drawn, straight ahead.
pub(super) const STRAIGHT_AHEAD_REACH: f32 = 50.0;
/// Where a drawn shot from a seat leaves: this far from the stand-in toward where it goes, so it
/// starts outside the body of the car it sits in (the car's own windows and doors would stop it).
pub(super) const SEAT_MUZZLE_AHEAD: f32 = 2.0;
/// A drawn shot ends this far short of the local player: hits on them are the server's to show.
pub(super) const PLAYER_CLEARANCE: f32 = 1.5;
/// A drawn shot shorter than this is not drawn.
pub(super) const SHORTEST_SHOT: f32 = 1.0;
/// A horizontal distance below this, in metres, has no direction.
const NO_LENGTH: f32 = 1e-3;

/// What a stand-in remembers of its acting between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Acting {
    /// Its player's flags last frame, for the rising and falling edges.
    pub flags: u16,
    pub shot_at: Option<Instant>,
    pub swung_at: Option<Instant>,
    pub ducked_at: Option<Instant>,
    /// Until when an action that started keeps the walk away.
    pub hold_until: Option<Instant>,
    /// Its ped may ragdoll (switched on at its first fall, and never off again: switching a
    /// limp ped's ragdoll off is what the game crashes on).
    pub ragdoll_allowed: bool,
}

/// One thing a stand-in is made to do this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Act {
    Jump,
    /// A climb or a vault.
    Climb,
    /// A reload; `standing`: as a task, which the walk would end; otherwise of the weapon only.
    Reload {
        standing: bool,
    },
    Swing,
    /// A shot toward its player's aim point (none: straight ahead); `first` of a burst;
    /// `seated`: fired from a vehicle's seat.
    Shoot {
        aim: Option<[f32; 3]>,
        first: bool,
        seated: bool,
    },
    /// Crouch for [`DUCK_FOR`].
    Duck,
    /// Its player went down: limp.
    FallLimp,
    /// Its player is up again.
    GetUp,
}

/// Whether `flag` is on now and was not before.
pub(super) fn rose(before: u16, now: u16, flag: u16) -> bool {
    now & flag != 0 && before & flag == 0
}

/// Whether `flag` was on before and is not now.
pub(super) fn fell(before: u16, now: u16, flag: u16) -> bool {
    rose(now, before, flag)
}

/// Whether something last done at `last` may be done again at `now`, `every` apart.
pub(super) fn due(last: Option<Instant>, now: Instant, every: Duration) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) >= every)
}

/// What a stand-in whose player has `pose` does this frame (`shots_left`: the frame's shots not
/// drawn yet, taken from; `is_gun`: whether a weapon fires bullets, asked only for a shot). A
/// dead player's acts nothing, and one in a vehicle only its shots. Only a gun's shots are drawn.
/// While its body is `busy` (the game has it limp or getting up) it is given no jump, climb, swing,
/// standing reload or crouch, which would pull it out: those are dropped, not given late, and a
/// crouch comes on the first free frame.
pub(super) fn decide(
    acting: &mut Acting,
    pose: &Transform,
    now: Instant,
    busy: bool,
    shots_left: &mut usize,
    is_gun: &mut dyn FnMut(u32) -> bool,
) -> Vec<Act> {
    let motion = pose.action();
    let before = acting.flags;
    acting.flags = motion.flags;
    let mut acts = Vec::new();
    if motion.has(action::DEAD) {
        return acts;
    }
    if motion.has(action::IN_VEHICLE) {
        // From a seat: no reload, crouch, swing or fall is shown, only the shots.
        if motion.has(action::SHOOTING) {
            acts.extend(shot(acting, pose, now, shots_left, is_gun, true));
        }
        return acts;
    }
    if rose(before, motion.flags, action::RAGDOLL) {
        acts.push(Act::FallLimp);
    } else if fell(before, motion.flags, action::RAGDOLL) {
        acts.push(Act::GetUp);
    }
    if motion.has(action::RAGDOLL) {
        return acts;
    }
    started(acting, pose, before, (now, busy), &mut acts);
    if motion.has(action::SHOOTING) {
        acts.extend(shot(acting, pose, now, shots_left, is_gun, false));
    }
    if !crouched_still(motion.flags, motion.gait) {
        acting.ducked_at = None;
    } else if !busy && due(acting.ducked_at, now, DUCK_EVERY) {
        acting.ducked_at = Some(now);
        acts.push(Act::Duck);
    }
    acts
}

/// The acts its player's flags start this frame (`before`: their flags last frame): climbs,
/// jumps, reloads and swings, each holding the walk while it plays. While `busy` only a reload on
/// the move (of the weapon alone) is given.
fn started(
    acting: &mut Acting,
    pose: &Transform,
    before: u16,
    (now, busy): (Instant, bool),
    acts: &mut Vec<Act>,
) {
    let motion = pose.action();
    let flags = motion.flags;
    let still = motion.gait == Gait::Still;
    let mut hold = |acts: &mut Vec<Act>, act: Act, length: Duration| {
        acts.push(act);
        acting.hold_until = Some(
            acting
                .hold_until
                .map_or(now + length, |until| until.max(now + length)),
        );
    };
    if !busy {
        if rose(before, flags, action::CLIMBING) {
            hold(acts, Act::Climb, CLIMB_HOLD);
        } else if rose(before, flags, action::JUMPING) {
            hold(acts, Act::Jump, JUMP_HOLD);
        }
    }
    if rose(before, flags, action::RELOADING) {
        if !still {
            acts.push(Act::Reload { standing: false });
        } else if !busy {
            hold(acts, Act::Reload { standing: true }, RELOAD_HOLD);
        }
    }
    if !busy && rose(before, flags, action::MELEE) && due(acting.swung_at, now, SWING_EVERY) {
        acting.swung_at = Some(now);
        hold(acts, Act::Swing, SWING_HOLD);
    }
}

/// The shot a stand-in whose player shoots draws this frame: none while the frame has no shot
/// left, too soon after its last, or when its player's weapon is no gun (`is_gun`, asked last).
/// `seated`: its player shoots from a vehicle's seat.
fn shot(
    acting: &mut Acting,
    pose: &Transform,
    now: Instant,
    shots_left: &mut usize,
    is_gun: &mut dyn FnMut(u32) -> bool,
    seated: bool,
) -> Option<Act> {
    let combat = pose.combat()?;
    let drawn = *shots_left > 0
        && due(acting.shot_at, now, SHOT_EVERY)
        && combat.weapon != 0
        && is_gun(combat.weapon);
    if !drawn {
        return None;
    }
    *shots_left -= 1;
    let first = due(acting.shot_at, now, BURST_GAP);
    acting.shot_at = Some(now);
    Some(Act::Shoot {
        aim: combat.aim,
        first,
        seated,
    })
}

/// Whether a player crouches standing still (and not aiming): only then is the stand-in
/// crouched, since a crouch task would end its walk.
pub(super) fn crouched_still(flags: u16, gait: Gait) -> bool {
    flags & action::CROUCHING != 0 && flags & action::AIMING == 0 && gait == Gait::Still
}

/// Whether the stand-in is kept from walking this frame: an action plays, its player is down or
/// climbs, or it crouches.
pub(super) fn held(acting: &Acting, pose: &Transform, now: Instant) -> bool {
    let motion = pose.action();
    if motion.has(action::DEAD | action::IN_VEHICLE) {
        return false;
    }
    motion.has(action::RAGDOLL | action::CLIMBING)
        || crouched_still(motion.flags, motion.gait)
        || acting.hold_until.is_some_and(|until| now < until)
}

/// Where a stand-in at `at`, facing `heading` (radians, the game's: 0 north, turning west),
/// draws a shot toward: its player's aim point, or straight ahead.
pub(super) fn shot_end(at: [f32; 3], heading: f32, aim: Option<[f32; 3]>) -> [f32; 3] {
    aim.unwrap_or([
        at[0] - heading.sin() * STRAIGHT_AHEAD_REACH,
        at[1] + heading.cos() * STRAIGHT_AHEAD_REACH,
        at[2] + MUZZLE_HEIGHT,
    ])
}

/// Where a drawn shot from a stand-in at `at` (facing `heading`) toward `end` leaves.
pub(super) fn muzzle(at: [f32; 3], heading: f32, end: [f32; 3]) -> [f32; 3] {
    let (x, y) = (end[0] - at[0], end[1] - at[1]);
    let flat = (x * x + y * y).sqrt();
    let (x, y) = if flat.is_finite() && flat > NO_LENGTH {
        (x / flat, y / flat)
    } else {
        (-heading.sin(), heading.cos())
    };
    [
        at[0] + x * MUZZLE_AHEAD,
        at[1] + y * MUZZLE_AHEAD,
        at[2] + MUZZLE_HEIGHT,
    ]
}

/// Where a drawn shot from a stand-in seated at `at` toward `end` leaves: [`SEAT_MUZZLE_AHEAD`]
/// toward it, in three dimensions. An end at the stand-in's own place gives that place (and the
/// shot is too short to draw).
pub(super) fn seat_muzzle(at: [f32; 3], end: [f32; 3]) -> [f32; 3] {
    let line = [end[0] - at[0], end[1] - at[1], end[2] - at[2]];
    let length = (line[0] * line[0] + line[1] * line[1] + line[2] * line[2]).sqrt();
    if !length.is_finite() || length <= NO_LENGTH {
        return at;
    }
    let share = SEAT_MUZZLE_AHEAD / length;
    [
        at[0] + line[0] * share,
        at[1] + line[1] * share,
        at[2] + line[2] * share,
    ]
}

/// The end of a drawn shot from `from` toward `to`, cut short [`PLAYER_CLEARANCE`] before it
/// would pass by the local player at `me`; none when too little is left to draw.
pub(super) fn spare(from: [f32; 3], to: [f32; 3], me: Option<[f32; 3]>) -> Option<[f32; 3]> {
    let line = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let length = (line[0] * line[0] + line[1] * line[1] + line[2] * line[2]).sqrt();
    if !length.is_finite() || length < SHORTEST_SHOT {
        return None;
    }
    let along = |share: f32| {
        [
            from[0] + line[0] * share,
            from[1] + line[1] * share,
            from[2] + line[2] * share,
        ]
    };
    let Some(me) = me else {
        return Some(to);
    };
    let towards = [me[0] - from[0], me[1] - from[1], me[2] - from[2]];
    let share = ((towards[0] * line[0] + towards[1] * line[1] + towards[2] * line[2])
        / (length * length))
        .clamp(0.0, 1.0);
    let nearest = along(share);
    let apart = crate::game::motion::distance(nearest, me);
    if apart >= PLAYER_CLEARANCE {
        return Some(to);
    }
    let kept = share * length - PLAYER_CLEARANCE;
    (kept >= SHORTEST_SHOT).then(|| along(kept / length))
}

/// The nearest of `targets` (entity, place) within `reach` of `at`, but `own`.
pub(super) fn nearest_within(
    at: [f32; 3],
    own: u128,
    targets: &[(u128, [f32; 3])],
    reach: f32,
) -> Option<u128> {
    targets
        .iter()
        .filter(|(guid, _)| *guid != own)
        .map(|(guid, place)| (*guid, crate::game::motion::distance(at, *place)))
        .filter(|(_, apart)| *apart <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(guid, _)| guid)
}
