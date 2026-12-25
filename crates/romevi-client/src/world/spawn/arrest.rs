// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An arrest by this game's own police (the server's `police` switch on). On a server the
//! story's scripts that would carry on after an arrest never run, so the player would stay
//! arrested until they leave. Once the game reads them as fully arrested for [`HELD_FOR`], they
//! are let go: the arrest state reset, the cuffs the arrest put on taken off, and the wanted
//! level cleared. Cuffs a resource put on before the arrest stay. A dead player is left to the
//! respawn.
//!
//! [`Arrest::step`] is the rule alone, with the clock passed in; [`tick`] reads the game and
//! carries the rule's step out with the game's natives. Whether `IS_PLAYER_BEING_ARRESTED` reads
//! true once the player is fully arrested needs checking in the game; if it never does, nothing
//! happens.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::game::{Game, NamedNative, native};

/// How long the player is read as fully arrested before they are let go: long enough that the
/// arrest is seen.
pub(super) const HELD_FOR: Duration = Duration::from_secs(5);
/// How long after a let-go the player may be let go again, while the game still reads them as
/// arrested.
pub(super) const AGAIN: Duration = Duration::from_secs(1);
/// The most let-goes of one arrest; after them one warning, and the arrest is left alone.
pub(super) const MAX_TRIES: u32 = 5;

/// What the game says of the player this time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Look {
    /// Fully arrested.
    pub(super) arrested: bool,
    pub(super) cuffed: bool,
    pub(super) dead: bool,
}

/// What to do this time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Nothing.
    Leave,
    /// Let the player go; `uncuff`: the cuffs came with the arrest, and come off.
    LetGo { uncuff: bool },
    /// The let-goes did not end the arrest: said once, then left alone.
    GiveUp,
}

/// One arrest followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Arrest {
    /// Since when the player is read as arrested and alive.
    pub(super) since: Option<Instant>,
    /// When they were last let go.
    pub(super) last: Option<Instant>,
    /// How often this arrest was let go (one more once given up).
    pub(super) tries: u32,
    /// Whether the player was cuffed before the arrest.
    pub(super) cuffed_before: bool,
}

impl Arrest {
    /// No arrest, nothing known.
    pub(super) const NEW: Self = Self {
        since: None,
        last: None,
        tries: 0,
        cuffed_before: false,
    };

    /// The step for this time: `on` is the server's `police` switch, `look` what the game says.
    pub(super) fn step(&mut self, on: bool, look: Look, now: Instant) -> Step {
        if !on || !look.arrested {
            *self = Self {
                cuffed_before: look.cuffed,
                ..Self::NEW
            };
            return Step::Leave;
        }
        if look.dead {
            *self = Self {
                cuffed_before: self.cuffed_before,
                ..Self::NEW
            };
            return Step::Leave;
        }
        let since = *self.since.get_or_insert(now);
        let held = now.saturating_duration_since(since) >= HELD_FOR;
        let due = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= AGAIN);
        if !held || !due || self.tries > MAX_TRIES {
            return Step::Leave;
        }
        self.tries += 1;
        self.last = Some(now);
        if self.tries > MAX_TRIES {
            return Step::GiveUp;
        }
        Step::LetGo {
            uncuff: look.cuffed && !self.cuffed_before,
        }
    }
}

static ARREST: Mutex<Arrest> = Mutex::new(Arrest::NEW);

/// The natives that carry `step` out on the player's `ped`. This game's
/// `CLEAR_PLAYER_WANTED_LEVEL` takes the player's ped, as the police switch calls it.
pub(super) fn calls(step: Step, ped: &Value) -> Vec<(&'static NamedNative, Vec<Value>)> {
    let Step::LetGo { uncuff } = step else {
        return Vec::new();
    };
    let mut calls = vec![(native!("RESET_PLAYER_ARREST_STATE"), vec![ped.clone()])];
    if uncuff {
        calls.push((native!("UNCUFF_PED"), vec![ped.clone()]));
    }
    calls.push((native!("CLEAR_PLAYER_WANTED_LEVEL"), vec![ped.clone()]));
    calls
}

/// What the game says of the player's `ped`: fully arrested (not while the arrest is under
/// way), cuffed, dead.
fn look(game: &Game, ped: &Value) -> Look {
    Look {
        arrested: game.bool(
            native!("IS_PLAYER_BEING_ARRESTED"),
            &[ped.clone(), json!(false)],
        ),
        cuffed: game.bool(native!("IS_PED_CUFFED"), std::slice::from_ref(ped)),
        dead: game.bool(native!("IS_ENTITY_DEAD"), std::slice::from_ref(ped)),
    }
}

/// Every second with the world's settings: an arrest by this game's police let go, while `on`
/// (the server's `police` switch).
pub(super) fn tick(game: &Game, on: bool, now: Instant) {
    let Ok(mut arrest) = ARREST.lock() else {
        return;
    };
    let ped = if on { game.ped() } else { None };
    let seen = ped.as_ref().map(|ped| look(game, ped)).unwrap_or_default();
    let step = arrest.step(on, seen, now);
    match step {
        Step::Leave => return,
        Step::LetGo { uncuff } => tracing::info!(
            "police: the arrest is let go (try {} of {MAX_TRIES}{})",
            arrest.tries,
            if uncuff { ", uncuffed" } else { "" }
        ),
        Step::GiveUp => {
            tracing::warn!("police: still arrested after {MAX_TRIES} tries; left alone");
        }
    }
    let Some(ped) = ped else {
        return;
    };
    for (native, args) in calls(step, &ped) {
        game.run(native, &args);
    }
}

/// Leaving the server's world: the arrest followed is forgotten.
pub(super) fn clear() {
    if let Ok(mut arrest) = ARREST.lock() {
        *arrest = Arrest::NEW;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame's worth of time.
    const FRAME: Duration = Duration::from_millis(100);

    const ARRESTED: Look = Look {
        arrested: true,
        cuffed: true,
        dead: false,
    };
    const FREE: Look = Look {
        arrested: false,
        cuffed: false,
        dead: false,
    };

    /// Step `arrest` with `look` from `start` to `start + until`, a [`FRAME`] apart; every step
    /// that was not [`Step::Leave`], with when it came.
    fn run(
        arrest: &mut Arrest,
        look: Look,
        start: Instant,
        until: Duration,
    ) -> Vec<(Duration, Step)> {
        let mut made = Vec::new();
        let mut elapsed = Duration::ZERO;
        while elapsed <= until {
            let step = arrest.step(true, look, start + elapsed);
            if step != Step::Leave {
                made.push((elapsed, step));
            }
            elapsed += FRAME;
        }
        made
    }

    #[test]
    fn a_player_not_arrested_is_never_let_go() {
        let mut arrest = Arrest::NEW;
        let cuffed = Look {
            cuffed: true,
            ..FREE
        };
        assert!(run(&mut arrest, FREE, Instant::now(), HELD_FOR * 4).is_empty());
        assert!(run(&mut arrest, cuffed, Instant::now(), HELD_FOR * 4).is_empty());
    }

    #[test]
    fn an_arrest_is_let_go_once_it_held_for_its_time() {
        let start = Instant::now();
        let mut arrest = Arrest::NEW;
        assert_eq!(arrest.step(true, ARRESTED, start), Step::Leave);
        let just_before = HELD_FOR - FRAME;
        assert_eq!(
            arrest.step(true, ARRESTED, start + just_before),
            Step::Leave
        );
        assert_eq!(
            arrest.step(true, ARRESTED, start + HELD_FOR),
            Step::LetGo { uncuff: true }
        );
    }

    #[test]
    fn an_arrest_that_ends_early_is_never_let_go() {
        let start = Instant::now();
        let mut arrest = Arrest::NEW;
        arrest.step(true, ARRESTED, start);
        assert_eq!(arrest.step(true, FREE, start + HELD_FOR / 2), Step::Leave);
        // Arrested again: its time starts over.
        assert_eq!(arrest.step(true, ARRESTED, start + HELD_FOR), Step::Leave);
        assert_eq!(arrest.step(true, FREE, start + HELD_FOR * 2), Step::Leave);
    }

    #[test]
    fn the_arrest_s_cuffs_come_off_and_earlier_cuffs_stay() {
        let start = Instant::now();
        let mut arrest = Arrest::NEW;
        arrest.step(true, FREE, start);
        arrest.step(true, ARRESTED, start);
        let step = arrest.step(true, ARRESTED, start + HELD_FOR);
        assert_eq!(step, Step::LetGo { uncuff: true });
        // Cuffed by a resource before the arrest: left on.
        let mut arrest = Arrest::NEW;
        arrest.step(
            true,
            Look {
                cuffed: true,
                ..FREE
            },
            start,
        );
        arrest.step(true, ARRESTED, start);
        let step = arrest.step(true, ARRESTED, start + HELD_FOR);
        assert_eq!(step, Step::LetGo { uncuff: false });
        // Arrested without cuffs: none to take off.
        let mut arrest = Arrest::NEW;
        let uncuffed = Look {
            cuffed: false,
            ..ARRESTED
        };
        arrest.step(true, uncuffed, start);
        let step = arrest.step(true, uncuffed, start + HELD_FOR);
        assert_eq!(step, Step::LetGo { uncuff: false });
    }

    #[test]
    fn let_goes_come_again_only_after_a_while_and_at_most_so_often() {
        let start = Instant::now();
        let mut arrest = Arrest::NEW;
        let made = run(
            &mut arrest,
            ARRESTED,
            start,
            HELD_FOR + AGAIN * (MAX_TRIES + 4),
        );
        let let_goes: Vec<Duration> = made
            .iter()
            .filter(|(_, step)| matches!(step, Step::LetGo { .. }))
            .map(|(at, _)| *at)
            .collect();
        assert_eq!(let_goes.len(), MAX_TRIES as usize);
        assert_eq!(let_goes[0], HELD_FOR);
        for pair in let_goes.windows(2) {
            assert!(pair[1] - pair[0] >= AGAIN);
        }
        // Then one warning, and nothing more.
        assert_eq!(made.len(), MAX_TRIES as usize + 1);
        assert_eq!(made.last().map(|(_, step)| *step), Some(Step::GiveUp));
    }

    #[test]
    fn a_dead_player_is_left_alone_and_the_count_starts_over() {
        let start = Instant::now();
        let mut arrest = Arrest::NEW;
        let dead = Look {
            dead: true,
            ..ARRESTED
        };
        assert!(run(&mut arrest, dead, start, HELD_FOR * 2).is_empty());
        let mut arrest = Arrest::NEW;
        run(&mut arrest, ARRESTED, start, HELD_FOR + AGAIN * MAX_TRIES);
        assert_eq!(arrest.step(true, dead, start + HELD_FOR * 4), Step::Leave);
        assert_eq!(arrest.tries, 0);
        let later = start + HELD_FOR * 5;
        let made = run(&mut arrest, ARRESTED, later, HELD_FOR);
        assert_eq!(made, [(HELD_FOR, Step::LetGo { uncuff: true })]);
    }

    #[test]
    fn police_off_forgets_the_arrest() {
        let start = Instant::now();
        let mut arrest = Arrest::NEW;
        arrest.step(true, ARRESTED, start);
        // Off, the game is not read.
        let unread = Look::default();
        assert_eq!(arrest.step(false, unread, start + HELD_FOR), Step::Leave);
        assert_eq!(arrest.since, None);
        // On again: the arrest's time starts over.
        assert_eq!(arrest.step(true, ARRESTED, start + HELD_FOR), Step::Leave);
        assert_eq!(
            arrest.step(true, ARRESTED, start + HELD_FOR * 2),
            Step::LetGo { uncuff: true }
        );
    }

    #[test]
    fn each_let_go_is_a_call_the_game_s_check_accepts() {
        let ped = json!("000000000000000000000000000000A1");
        let names = |step| -> Vec<&str> {
            calls(step, &ped)
                .iter()
                .map(|(native, _)| native.name())
                .collect()
        };
        assert_eq!(
            names(Step::LetGo { uncuff: true }),
            [
                "RESET_PLAYER_ARREST_STATE",
                "UNCUFF_PED",
                "CLEAR_PLAYER_WANTED_LEVEL"
            ]
        );
        assert_eq!(
            names(Step::LetGo { uncuff: false }),
            ["RESET_PLAYER_ARREST_STATE", "CLEAR_PLAYER_WANTED_LEVEL"]
        );
        assert!(names(Step::Leave).is_empty() && names(Step::GiveUp).is_empty());
        for (native, args) in calls(Step::LetGo { uncuff: true }, &ped) {
            let native = native.native().unwrap();
            let wire = romevi_natives::prepare(native, &args).unwrap();
            let mut scratch = romevi_natives::Scratch::heap(1 << 16);
            romevi_natives::marshal(native, &wire, &mut scratch).unwrap();
        }
    }
}
