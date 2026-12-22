// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One pair judged by rays, and the reasons a pair is shown or hidden. The cheap tests (own,
//! marked, near, held) are the schedule's ([`super::pairs`]); here are the rays, cheapest first:
//! the first clear one ends it.
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use super::Scene;
use super::points::{Body, Eye, LOOKAHEAD_STEP, ahead, distance, halfway};

/// What a pair's target is: another player, or a shared entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Subject {
    Player(PlayerId),
    Entity(EntityId),
}

/// Why a pair is shown or hidden: what `visibility why` prints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    /// What the viewer simulates, sits in or is attached to.
    Own,
    /// A resource's mark: always shown, shown to this viewer, or the viewer sees all.
    Marked,
    /// The occupant of a shown vehicle, or the vehicle of a shown player.
    Coupled,
    /// Within `visibility_near`.
    Near,
    /// It makes a sound the viewer hears.
    Loud,
    /// Last in sight less than `visibility_hold_ms` ago.
    Held,
    /// A ray from the eye reaches it now.
    ClearNow,
    /// A ray between the points round the eye and round it is clear.
    ClearAround,
    /// A ray is clear once both moved along their velocity by the look-ahead.
    ClearSoon,
    /// Its check is overdue: shown on doubt.
    Overdue,
    /// Nothing hides it: `visibility off`, or nothing in the scene.
    Open,
    /// Behind cover.
    Hidden,
    /// A resource made it never shown to this viewer.
    Never,
}

impl Reason {
    /// Whether a pair of this reason is shown.
    pub(crate) fn shown(self) -> bool {
        !matches!(self, Self::Hidden | Self::Never)
    }

    /// How the console says it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Own => "own",
            Self::Marked => "marked",
            Self::Coupled => "coupled",
            Self::Near => "near",
            Self::Loud => "loud",
            Self::Held => "held",
            Self::ClearNow => "clear now",
            Self::ClearAround => "clear around",
            Self::ClearSoon => "clear soon",
            Self::Overdue => "overdue",
            Self::Open => "open",
            Self::Hidden => "hidden",
            Self::Never => "never shown",
        }
    }
}

/// Rays tested against a scene in one bucket, each one spent from a budget.
pub(crate) struct Rays<'a> {
    pub(crate) scene: &'a Scene,
    pub(crate) bucket: u32,
    /// Rays left; none: no limit.
    pub(crate) left: Option<u32>,
    /// Rays spent.
    pub(crate) spent: u32,
}

impl<'a> Rays<'a> {
    /// Rays in `scene`'s `bucket`, at most `budget` of them.
    pub(crate) fn new(scene: &'a Scene, bucket: u32, budget: Option<u32>) -> Self {
        Self {
            scene,
            bucket,
            left: budget,
            spent: 0,
        }
    }

    /// Whether the segment is clear; none when the budget is spent.
    pub(crate) fn clear(&mut self, from: [f32; 3], to: [f32; 3]) -> Option<bool> {
        self.spend()?;
        Some(!self.scene.blocked(self.bucket, from, to))
    }

    /// One ray off the budget; none when it is spent.
    fn spend(&mut self) -> Option<()> {
        if let Some(left) = self.left.as_mut() {
            *left = left.checked_sub(1)?;
        }
        self.spent += 1;
        Some(())
    }

    /// Whether any segment from one of `from` to one of `to` is clear; none when the budget
    /// ran out before an answer.
    pub(crate) fn any_clear(&mut self, from: &[[f32; 3]], to: &[[f32; 3]]) -> Option<bool> {
        self.any(from, to, false)
    }

    /// The same for the rays round a pair: the map's part is tested between the points snapped
    /// to their cells, through the shared cache ([`super::cells`]).
    pub(crate) fn any_clear_around(&mut self, from: &[[f32; 3]], to: &[[f32; 3]]) -> Option<bool> {
        self.any(from, to, true)
    }

    fn any(&mut self, from: &[[f32; 3]], to: &[[f32; 3]], around: bool) -> Option<bool> {
        for start in from {
            for end in to {
                self.spend()?;
                let blocked = if around {
                    self.scene.blocked_around(self.bucket, *start, *end)
                } else {
                    self.scene.blocked(self.bucket, *start, *end)
                };
                if !blocked {
                    return Some(true);
                }
            }
        }
        Some(false)
    }
}

/// What the rays say of `target` from `eye`, with the margin round both (`margin`, metres) and
/// the look-ahead (`lookahead`, seconds): the test that showed it, or [`Reason::Hidden`]; none
/// when the budget ran out first.
pub(crate) fn by_rays(
    eye: &Eye,
    target: &Body,
    (margin, lookahead): (f32, f32),
    rays: &mut Rays,
) -> Option<Reason> {
    let point = eye.point();
    if rays.any_clear(&[point], &target.middle_and_top())? {
        return Some(Reason::ClearNow);
    }
    let from = eye.around(target.at, margin);
    let to = target.around(point, margin);
    if rays.any_clear_around(&from, &to)? {
        return Some(Reason::ClearAround);
    }
    let eye_then = ahead(point, eye.velocity, lookahead);
    let target_then = ahead(target.at, target.velocity, lookahead);
    if rays.clear(eye_then, target_then)? {
        return Some(Reason::ClearSoon);
    }
    let moved = distance(point, eye_then).max(distance(target.at, target_then));
    if moved > LOOKAHEAD_STEP
        && rays.clear(halfway(point, eye_then), halfway(target.at, target_then))?
    {
        return Some(Reason::ClearSoon);
    }
    Some(Reason::Hidden)
}

/// Whether `target` is in the open from a point (a shot's origin, a blast's centre): a ray from
/// one of the points round `from` to `toward` or one of the points round the target is clear.
/// No budget: a hit is judged whole.
pub(crate) fn exposed(
    (scene, bucket): (&Scene, u32),
    from: &Eye,
    target: &Body,
    toward: Option<[f32; 3]>,
    margin: f32,
) -> bool {
    let mut rays = Rays::new(scene, bucket, None);
    let origin = from.point();
    let mut ends: Vec<[f32; 3]> = target.middle_and_top().to_vec();
    ends.extend(target.around(origin, margin));
    ends.extend(toward);
    rays.any_clear(&from.around(target.at, margin), &ends)
        .unwrap_or(true)
}
