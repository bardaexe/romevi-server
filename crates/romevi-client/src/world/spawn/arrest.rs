// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An arrest, by this game's own police or by a ped a resource told to (`TASK_ARREST_PED`). On a
//! server the story's scripts that would carry on after an arrest never run, so the player would
//! stay under the game's "Busted" screen until they leave. While the server's `arrest_release` is
//! on, a player the game reads as arrested for [`HELD_FOR`] is let go: the arrest state reset, the
//! cuffs the arrest put on taken off, and the wanted level cleared. Cuffs a resource put on before
//! the arrest stay, and so do the cuffs resources keep on the player (`player:SetCuffed`): while
//! the server says so, no cuffs are taken off at all. One `UNCUFF_PED` does not always take the
//! arrest's cuffs off, so they are looked at afterwards and it is called again until they are
//! off. A dead player is left to the respawn.
//!
//! [`Arrest::step`] is the rule alone, with the clock passed in; [`tick`] reads the game and
//! carries the rule's step out with the game's natives. What the game says of an arrest and what
//! ends it was seen in the game (`docs/design/NATIVES-TRACED.md`, "An arrest").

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
/// Cuffs put on no longer than this before the player reads as arrested are the arrest's: the
/// officer puts them on first.
pub(super) const CUFFING: Duration = Duration::from_secs(3);
/// The most let-goes of one arrest; after them one warning, and the arrest is left alone.
pub(super) const MAX_TRIES: u32 = 5;
/// How often the arrest's cuffs are taken off again once the player is let go and still wears
/// them, a look apart; then one warning.
pub(super) const MAX_UNCUFFS: u32 = 15;

/// What the game says of the player this time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Look {
    /// Fully arrested.
    pub(super) arrested: bool,
    pub(super) cuffed: bool,
    pub(super) dead: bool,
    /// The server says resources keep the player cuffed: the cuffs are theirs, not the arrest's.
    pub(super) kept_cuffed: bool,
}

/// What to do this time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Nothing.
    Leave,
    /// Let the player go; `uncuff`: the cuffs came with the arrest, and come off.
    LetGo { uncuff: bool },
    /// The player is free but still wears the arrest's cuffs: taken off again.
    Uncuff,
    /// The arrest's cuffs did not come off: said once, then left alone.
    CuffsStay,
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
    /// Since when the player was cuffed before the arrest.
    pub(super) cuffed_since: Option<Instant>,
    /// Whether the cuffs are not the arrest's ([`CUFFING`]).
    pub(super) cuffed_before: bool,
    /// How often the arrest's cuffs were taken off again, from the let-go that took them off
    /// until they are seen off: until then what the player wears is the arrest's.
    pub(super) uncuffs: Option<u32>,
}

impl Arrest {
    /// No arrest, nothing known.
    pub(super) const NEW: Self = Self {
        since: None,
        last: None,
        tries: 0,
        cuffed_since: None,
        cuffed_before: false,
        uncuffs: None,
    };

    /// The step for this time: `on` is the server's `arrest_release`
    /// switch, `look` what the game says.
    pub(super) fn step(&mut self, on: bool, look: Look, now: Instant) -> Step {
        if !on || !look.cuffed || look.kept_cuffed {
            self.uncuffs = None;
        }
        if !on || !look.arrested {
            if let Some(uncuffs) = self.uncuffs {
                return self.uncuff_again(uncuffs, look.dead);
            }
            let cuffed_since = look.cuffed.then(|| self.cuffed_since.unwrap_or(now));
            *self = Self {
                cuffed_since,
                ..Self::NEW
            };
            return Step::Leave;
        }
        if look.dead {
            *self = Self {
                cuffed_since: self.cuffed_since.filter(|_| self.cuffed_before),
                uncuffs: self.uncuffs,
                ..Self::NEW
            };
            return Step::Leave;
        }
        if self.since.is_none() {
            let long = |at| now.saturating_duration_since(at) >= CUFFING;
            self.cuffed_before = self.cuffed_since.is_some_and(long);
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
        let uncuff = look.cuffed && !self.cuffed_before && !look.kept_cuffed;
        if uncuff {
            self.uncuffs = Some(0);
        }
        Step::LetGo { uncuff }
    }

    /// The player is not arrested any more and still wears the arrest's cuffs, taken off again
    /// `uncuffs` times so far. The next arrest starts from here with none of its own followed.
    fn uncuff_again(&mut self, uncuffs: u32, dead: bool) -> Step {
        *self = Self {
            uncuffs: Some(uncuffs),
            ..Self::NEW
        };
        if dead {
            return Step::Leave;
        }
        if uncuffs == MAX_UNCUFFS {
            self.uncuffs = None;
            return Step::CuffsStay;
        }
        self.uncuffs = Some(uncuffs + 1);
        Step::Uncuff
    }
}

/// The game system: off, an arrest is a resource's to end.
pub(super) const SYSTEM: &str = "arrest_release";

static ARREST: Mutex<Arrest> = Mutex::new(Arrest::NEW);

/// The natives that carry `step` out on the player's `ped`. This game's
/// `CLEAR_PLAYER_WANTED_LEVEL` takes the player's ped, as the police switch calls it.
pub(super) fn calls(step: Step, ped: &Value) -> Vec<(&'static NamedNative, Vec<Value>)> {
    let uncuff = match step {
        Step::LetGo { uncuff } => uncuff,
        Step::Uncuff => return vec![(native!("UNCUFF_PED"), vec![ped.clone()])],
        Step::Leave | Step::CuffsStay | Step::GiveUp => return Vec::new(),
    };
    let mut calls = vec![(native!("RESET_PLAYER_ARREST_STATE"), vec![ped.clone()])];
    if uncuff {
        calls.push((native!("UNCUFF_PED"), vec![ped.clone()]));
    }
    calls.push((native!("CLEAR_PLAYER_WANTED_LEVEL"), vec![ped.clone()]));
    calls
}

/// What the game says of the player's `ped`: fully arrested (not while the arrest is under
/// way), cuffed, dead; `kept_cuffed` as the server said.
fn look(game: &Game, ped: &Value, kept_cuffed: bool) -> Look {
    Look {
        arrested: game.bool(
            native!("IS_PLAYER_BEING_ARRESTED"),
            &[ped.clone(), json!(false)],
        ),
        cuffed: game.bool(native!("IS_PED_CUFFED"), std::slice::from_ref(ped)),
        dead: game.bool(native!("IS_ENTITY_DEAD"), std::slice::from_ref(ped)),
        kept_cuffed,
    }
}

/// Every second with the world's settings: an arrest let go, while `on` (the server's
/// `arrest_release` switch), leaving on the cuffs resources keep (`kept_cuffed`).
pub(super) fn tick(game: &Game, on: bool, kept_cuffed: bool, now: Instant) {
    let Ok(mut arrest) = ARREST.lock() else {
        return;
    };
    let ped = if on { game.ped() } else { None };
    let seen = ped
        .as_ref()
        .map(|ped| look(game, ped, kept_cuffed))
        .unwrap_or_default();
    let step = arrest.step(on, seen, now);
    match step {
        Step::Leave => return,
        Step::LetGo { uncuff } => tracing::info!(
            "arrest: the player is let go (try {} of {MAX_TRIES}{})",
            arrest.tries,
            if uncuff { ", uncuffed" } else { "" }
        ),
        Step::Uncuff => tracing::info!(
            "arrest: the arrest's cuffs are still on; taken off again (try {} of {MAX_UNCUFFS})",
            arrest.uncuffs.unwrap_or_default()
        ),
        Step::CuffsStay => {
            tracing::warn!("arrest: its cuffs are still on after {MAX_UNCUFFS} tries; left alone");
        }
        Step::GiveUp => {
            tracing::warn!("arrest: still arrested after {MAX_TRIES} tries; left alone");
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
        kept_cuffed: false,
    };
    const FREE: Look = Look {
        arrested: false,
        cuffed: false,
        dead: false,
        kept_cuffed: false,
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
        let cuffed = Look {
            cuffed: true,
            ..FREE
        };
        // Cuffed by a resource before the arrest: left on; by the officer as it happens: taken off.
        for (before, uncuff) in [(CUFFING, false), (CUFFING / 2, true)] {
            let mut arrest = Arrest::NEW;
            arrest.step(true, cuffed, start);
            arrest.step(true, ARRESTED, start + before);
            let step = arrest.step(true, ARRESTED, start + before + HELD_FOR);
            assert_eq!(step, Step::LetGo { uncuff });
        }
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
    fn the_arrest_s_cuffs_are_taken_off_until_they_are_off() {
        const CUFFED: Look = Look {
            arrested: false,
            ..ARRESTED
        };
        let second = Duration::from_secs(1);
        let start = Instant::now();
        let let_go = |arrest: &mut Arrest| {
            arrest.step(true, FREE, start);
            arrest.step(true, ARRESTED, start);
            let step = arrest.step(true, ARRESTED, start + HELD_FOR);
            assert_eq!(step, Step::LetGo { uncuff: true });
        };
        let mut arrest = Arrest::NEW;
        let_go(&mut arrest);
        let free = start + HELD_FOR + second;
        assert_eq!(arrest.step(true, CUFFED, free), Step::Uncuff);
        assert_eq!(arrest.step(true, CUFFED, free + second), Step::Uncuff);
        // Dead: nothing is done, and they are still the arrest's afterwards.
        let dead = Look {
            dead: true,
            ..CUFFED
        };
        assert_eq!(arrest.step(true, dead, free + second * 2), Step::Leave);
        // Arrested again long after, never seen without them: they come off with this let-go too.
        let again = free + CUFFING * 2;
        assert_eq!(arrest.step(true, ARRESTED, again), Step::Leave);
        assert_eq!(
            arrest.step(true, ARRESTED, again + HELD_FOR),
            Step::LetGo { uncuff: true }
        );
        // Off once: cuffs put on later are a resource's.
        let off = again + HELD_FOR + second;
        assert_eq!(arrest.step(true, FREE, off), Step::Leave);
        assert_eq!(arrest.step(true, CUFFED, off + second), Step::Leave);
        let third = off + second + CUFFING;
        arrest.step(true, ARRESTED, third);
        assert_eq!(
            arrest.step(true, ARRESTED, third + HELD_FOR),
            Step::LetGo { uncuff: false }
        );
        // Cuffs that never come off: so many tries, one warning, then nothing more.
        let mut arrest = Arrest::NEW;
        let_go(&mut arrest);
        let mut now = free;
        for _ in 0..MAX_UNCUFFS {
            assert_eq!(arrest.step(true, CUFFED, now), Step::Uncuff);
            now += second;
        }
        assert_eq!(arrest.step(true, CUFFED, now), Step::CuffsStay);
        assert_eq!(arrest.step(true, CUFFED, now + second), Step::Leave);
        // Switched off meanwhile: a resource decides about them.
        let mut arrest = Arrest::NEW;
        let_go(&mut arrest);
        arrest.step(false, Look::default(), free);
        assert_eq!(arrest.step(true, CUFFED, free + second), Step::Leave);
    }

    #[test]
    fn the_cuffs_resources_keep_stay_on_through_the_release() {
        let kept = Look {
            kept_cuffed: true,
            ..ARRESTED
        };
        let start = Instant::now();
        // Cuffed by a resource as the arrest happens: let go, cuffs on.
        let mut arrest = Arrest::NEW;
        arrest.step(true, kept, start);
        assert_eq!(
            arrest.step(true, kept, start + HELD_FOR),
            Step::LetGo { uncuff: false }
        );
        // Free and still cuffed: nothing taken off, no warning, however long.
        let free = Look {
            arrested: false,
            ..kept
        };
        let after = start + HELD_FOR + AGAIN;
        assert!(run(&mut arrest, free, after, AGAIN * (MAX_UNCUFFS + 2)).is_empty());
        // A resource cuffs them after an arrest's let-go that took the arrest's cuffs off: those
        // tries stop at once.
        let mut arrest = Arrest::NEW;
        arrest.step(true, ARRESTED, start);
        let step = arrest.step(true, ARRESTED, start + HELD_FOR);
        assert_eq!(step, Step::LetGo { uncuff: true });
        assert!(run(&mut arrest, free, after, AGAIN * (MAX_UNCUFFS + 2)).is_empty());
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
    fn switched_off_it_forgets_the_arrest() {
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
        assert_eq!(names(Step::Uncuff), ["UNCUFF_PED"]);
        assert!(names(Step::CuffsStay).is_empty());
        assert!(names(Step::Leave).is_empty() && names(Step::GiveUp).is_empty());
        for (native, args) in calls(Step::LetGo { uncuff: true }, &ped) {
            let native = native.native().unwrap();
            let wire = romevi_natives::prepare(native, &args).unwrap();
            let mut scratch = romevi_natives::Scratch::heap(1 << 16);
            romevi_natives::marshal(native, &wire, &mut scratch).unwrap();
        }
    }
}
