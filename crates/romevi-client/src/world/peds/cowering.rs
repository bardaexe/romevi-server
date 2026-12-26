// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A cowering ped is seen cowering in every game: a copy another game simulates is given the
//! game's own cowering once for each order, in place of the walk that brings it where the views have
//! it. It is put there only when it is far from it.

use std::time::Instant;

use romevi_session::entity::{Task, ped_flag};
use serde_json::json;

use crate::game::{Game, motion, native};

use super::copies::Copy;
use super::tasks::cower;
use super::tick::Shown;

/// What a copy needs this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// It does not cower: it walks as any copy.
    Walk,
    /// It cowered, and no longer does: its task ends, then it walks.
    Stop,
    /// It starts to cower, for the order of this number.
    Start(u16),
    /// It cowers already.
    Stay,
}

/// The step from the order it cowers for here (`shown`) to the one it has (`wanted`: none when it
/// is not to cower).
pub(super) fn step(shown: Option<u16>, wanted: Option<u16>) -> Step {
    match (shown, wanted) {
        (None, None) => Step::Walk,
        (Some(_), None) => Step::Stop,
        (Some(shown), Some(wanted)) if shown == wanted => Step::Stay,
        (_, Some(wanted)) => Step::Start(wanted),
    }
}

/// Whether the copy cowers this frame, and so is not walked; `far` says whether it is far from
/// where the views have it.
pub(super) fn copy_cowers(
    game: &Game,
    copy: &mut Copy,
    this: &Shown,
    far: impl FnOnce() -> bool,
) -> bool {
    let detail = this.detail;
    let ordered = matches!(detail.task, Task::Cower) && detail.flags & ped_flag::TASK_ENDED == 0;
    let wanted = (ordered && !this.dead && copy.seated.is_none()).then_some(detail.task_number);
    let step = step(copy.task.map(|(number, ..)| number), wanted);
    match step {
        Step::Walk => return false,
        Step::Stop => {
            copy.task = None;
            copy.tasked = None;
            if !this.dead {
                let still = [this.ped.clone(), json!(false), json!(false)];
                game.run(native!("CLEAR_PED_TASKS"), &still);
            }
            return false;
        }
        Step::Start(_) | Step::Stay => {}
    }
    let body = &this.shared.body;
    if far() {
        motion::put(game, &this.ped, body.position, body.heading().to_radians());
    }
    if let Step::Start(number) = step
        && cower(game, this.ped.clone())
    {
        copy.task = Some((number, Instant::now(), false));
        copy.tasked = None;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_starts_to_cower_once_for_each_order_and_stops_with_it() {
        assert_eq!(step(None, None), Step::Walk);
        assert_eq!(step(None, Some(4)), Step::Start(4));
        assert_eq!(step(Some(4), Some(4)), Step::Stay);
        assert_eq!(step(Some(4), Some(5)), Step::Start(5));
        assert_eq!(step(Some(5), None), Step::Stop);
    }
}
