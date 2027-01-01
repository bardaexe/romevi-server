// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The tasks every game shows on its own copy of a ped: cowering and animations. The server's detail
//! names the task, so a game that comes later or takes the ped over knows it too.
//!
//! A copy another game simulates starts the task once for each order, at the place the views have,
//! and is not walked while it runs; it is put back only when it is off that place. An animation
//! that plays beside what the ped does (the game's secondary task) leaves the walk alone. The copy
//! stops when the simulating game said the task ended, or with the next order. A game that joins in
//! the middle starts a clip from its beginning: nobody knows how far it is.
//!
//! When the ped changes hands, a task that runs on the copy goes on ([`goes_on`]).

use std::time::Instant;

use romevi_session::entity::{PedDetail, Task, ped_flag};
use serde_json::json;

use crate::game::{Game, motion, native};

use super::copies::Copy;
use super::tasks::{animation, dictionary_loads, start};
use super::tick::Shown;

/// How far (metres) the copy may be from its place while it is not walked: less than anybody sees
/// on a seat or at a counter would put it there again and again.
const OFF_PLACE: f32 = 0.5;

/// What a copy needs this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// It has no such task: it walks as any copy.
    Walk,
    /// It had one, and no longer has: that ends, then it walks.
    Stop,
    /// It starts the order of this number; `first` stops the one before.
    Start { number: u16, first: bool },
    /// It runs already.
    Stay,
}

/// The step from the order it runs here (`running`) to the one it has (`wanted`: none when it
/// has none that every game shows).
fn step(running: Option<u16>, wanted: Option<u16>) -> Step {
    match (running, wanted) {
        (None, None) => Step::Walk,
        (Some(_), None) => Step::Stop,
        (Some(running), Some(wanted)) if running == wanted => Step::Stay,
        (running, Some(number)) => Step::Start {
            number,
            first: running.is_some(),
        },
    }
}

/// The number of the ped's order when it is one every game shows and it has not ended.
fn wanted(detail: &PedDetail, dead: bool, seated: bool) -> Option<u16> {
    let everywhere = match detail.task {
        Task::Animation { .. } => true,
        Task::Cower => !seated,
        _ => false,
    };
    let runs = everywhere && !dead && detail.flags & ped_flag::TASK_ENDED == 0;
    runs.then_some(detail.task_number)
}

/// Whether the ped's task plays beside what it does.
fn beside(task: &Task) -> bool {
    animation(task).is_some_and(|block| block.secondary())
}

/// What this game knows of a ped's task when the ped changes hands: kept when it runs here and every
/// game shows it, so it goes on instead of starting over.
pub(super) fn goes_on(
    copy: &mut Copy,
    detail: &PedDetail,
    dead: bool,
) -> Option<(u16, Instant, bool)> {
    let now = wanted(detail, dead, copy.seated.is_some());
    copy.beside = beside(&detail.task);
    copy.task
        .filter(|(number, _, ended)| !ended && now == Some(*number))
}

/// Whether the copy runs such a task instead of being walked; `apart` says how far (metres) it
/// is from its place.
pub(super) fn runs(
    game: &Game,
    copy: &mut Copy,
    this: &Shown,
    apart: impl FnOnce() -> Option<f32>,
) -> bool {
    let task = &this.detail.task;
    let seated = copy.seated.is_some();
    let running = copy.task.map(|(number, ..)| number);
    match step(running, wanted(this.detail, this.dead, seated)) {
        Step::Walk => return false,
        Step::Stop => {
            stop(game, copy, this);
            return false;
        }
        Step::Start { number, first } => {
            // It walks on while the animation's dictionary loads.
            if let Task::Animation { dictionary, .. } = task
                && dictionary_loads(game, dictionary)
            {
                return false;
            }
            if first {
                stop(game, copy, this);
            }
            copy.beside = beside(task);
            if !copy.beside && !seated {
                put(game, this);
            }
            if start(game, None, this.guid, task) {
                copy.task = Some((number, Instant::now(), false));
                copy.tasked = None;
            }
        }
        Step::Stay => {
            if !copy.beside && !seated && apart().is_some_and(|metres| metres > OFF_PLACE) {
                put(game, this);
            }
        }
    }
    !copy.beside
}

/// The copy's task ends.
fn stop(game: &Game, copy: &mut Copy, this: &Shown) {
    copy.task = None;
    copy.tasked = None;
    let secondary = std::mem::take(&mut copy.beside);
    if this.dead {
        return;
    }
    if secondary {
        let ped = std::slice::from_ref(&this.ped);
        game.run(native!("CLEAR_PED_SECONDARY_TASK"), ped);
    } else {
        let still = [this.ped.clone(), json!(false), json!(false)];
        game.run(native!("CLEAR_PED_TASKS"), &still);
    }
}

fn put(game: &Game, this: &Shown) {
    let body = &this.shared.body;
    let heading = body.heading().to_radians();
    motion::put(game, &this.ped, body.position, heading);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn animated(ai_flags: i32) -> Task {
        Task::Animation {
            dictionary: "a@b".into(),
            name: "idle".into(),
            flags: 1,
            duration: -1,
            ai_flags,
            ik_flags: 0,
            blend_in_ms: 125,
            blend_out_ms: 125,
            filter: 0,
        }
    }

    fn ordered(task: Task) -> PedDetail {
        PedDetail {
            task,
            task_number: 4,
            ..PedDetail::default()
        }
    }

    #[test]
    fn a_copy_starts_once_for_each_order_and_stops_with_it() {
        assert_eq!(step(None, None), Step::Walk);
        let start = |number, first| Step::Start { number, first };
        assert_eq!(step(None, Some(4)), start(4, false));
        assert_eq!(step(Some(4), Some(4)), Step::Stay);
        assert_eq!(step(Some(4), Some(5)), start(5, true));
        assert_eq!(step(Some(5), None), Step::Stop);
    }

    #[test]
    fn every_game_shows_cowering_and_animations_until_they_end() {
        for task in [Task::Cower, animated(0)] {
            let mut detail = ordered(task);
            assert_eq!(wanted(&detail, false, false), Some(4));
            assert_eq!(wanted(&detail, true, false), None, "dead");
            detail.flags |= ped_flag::TASK_ENDED;
            assert_eq!(wanted(&detail, false, false), None, "ended");
        }
        assert_eq!(wanted(&ordered(animated(0)), false, true), Some(4));
        assert_eq!(wanted(&ordered(Task::Cower), false, true), None, "seated");
        for task in [Task::Stand, Task::Wander, Task::Flee { target: 3 }] {
            assert_eq!(wanted(&ordered(task), false, false), None);
        }
    }

    #[test]
    fn only_an_animation_of_the_secondary_task_plays_beside_the_walk() {
        assert!(beside(&animated(1)));
        assert!(!beside(&animated(0)) && !beside(&Task::Cower));
    }
}
