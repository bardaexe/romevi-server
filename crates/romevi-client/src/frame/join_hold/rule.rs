// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When the join's loading screen comes down: the rule alone, with the clock passed in.
//!
//! The game asks to take its loading screen down when its world is up (the held screen's gate
//! notes the ask). From then the screen stays until the story is isolated, the player's look is
//! not being made, and the join spawn is placed and landed (or a resource holds the spawn:
//! then until its page has the keyboard, or a camera of its own shows, as [`Shows`] says). Past [`JOIN_HOLD_LIMIT`] it comes down all the same, naming what was
//! still awaited; past [`NO_SPAWN_LIMIT`] already when a spawn that nobody ordered is all that is. Until the server let the player in (a resource may hold the join for as long
//! as it likes: a queue) the screen stays and the limit does not run: it counts from the later
//! of the ask and the join. Without the gate (the screen could not be held) the game takes it down itself:
//! the rule only notes when, which ends the UI's hiding.

use std::time::{Duration, Instant};

/// The longest the loading screen is held after the game asked to take it down: past it, it
/// comes down whatever is still awaited. What it bounds is how fast one PC makes the player's
/// person and loads the ground at the spawn.
pub(crate) const JOIN_HOLD_LIMIT: Duration = Duration::from_secs(60);

/// The longest it is held for what a resource that holds the spawn shows, once nothing else is awaited:
/// a resource may hold it and show nothing that counts.
pub(crate) const SHOWS_LIMIT: Duration = Duration::from_secs(15);
/// The longest it is held for a spawn alone, with nothing else awaited: a server whose resources spawn
/// nobody would keep every player under it for [`JOIN_HOLD_LIMIT`]. A resource that takes longer to
/// know the place holds the spawn meanwhile.
pub(crate) const NO_SPAWN_LIMIT: Duration = Duration::from_secs(20);
/// How [`missing`] names a spawn no resource ordered yet.
const THE_SPAWN: &str = "the spawn";
/// How [`missing`] names the camera over the sky.
const THE_CAMERA: &str = "the camera";
/// How [`missing`] names that screen.
const ITS_SCREEN: &str = "a page with the focus or a camera of the resource that holds the spawn";

/// What a resource that holds the spawn has for the player to see. A page without the focus (a chat, a
/// HUD) says nothing: it is there on every join.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shows {
    /// A page that was given the keyboard or the mouse, and is there.
    Page,
    /// A camera of its own (`RENDER_SCRIPT_CAMS`).
    Camera,
}

/// What the game and the framework say, in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Facts {
    /// The server let the player in: the session is online.
    pub joined: bool,
    /// The game asked to take its loading screen down (noted by the gate).
    pub asked: bool,
    /// The loading screen is held by the gate.
    pub gate: bool,
    /// The game's loading screen reads as up (`GET_IS_LOADING_SCREEN_ACTIVE`).
    pub screen_up: bool,
    /// The story is isolated: no story script alive, starts refused.
    pub isolated: bool,
    /// The player's own look is being made.
    pub look_busy: bool,
    /// The join spawn is placed.
    pub spawn_placed: bool,
    /// The join spawn has landed: the ground around the player read as loaded, or its wait ran
    /// out.
    pub spawn_landed: bool,
    /// The server says a resource holds the player's spawn.
    pub spawn_held: bool,
    /// What a resource has for the player to see before the spawn, if anything.
    pub shows: Option<Shows>,
    /// A resource ended the loading screen (`player.LoadingScreen:Hide`): the spawn is not awaited.
    pub ended: bool,
    /// The camera is in the sky, to be seen when the screen goes (`crate::world::sky::arrive`), or
    /// none comes. It is the last thing awaited: it goes up once nothing else is.
    pub camera: bool,
}

/// Where the join's loading screen is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Loading,
    Shown,
}

/// What a frame decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Wait,
    /// Take the loading screen down: everything is ready, `waited` after the game asked.
    Release {
        waited: Duration,
    },
    /// Take it down all the same: [`JOIN_HOLD_LIMIT`] passed with `missing` still awaited.
    ReleaseLate {
        waited: Duration,
        missing: Vec<&'static str>,
    },
}

/// The join's loading screen, from the first frame to the one it comes down in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rule {
    stage: Stage,
    /// A frame was seen already.
    observed: bool,
    /// The screen read as up once.
    seen_up: bool,
    /// When the game asked (or, without the gate, when the screen was seen down).
    asked_at: Option<Instant>,
    /// When the session was first seen online.
    joined_at: Option<Instant>,
    /// The one thing awaited, while it is one alone that has a limit of its own, and since when.
    alone: Option<(&'static str, Instant)>,
}

/// What is still awaited, in the words of the log: [`unready`], and once that is nothing, the camera.
pub(crate) fn missing(facts: &Facts) -> Vec<&'static str> {
    let mut missing = unready(facts);
    if missing.is_empty() && !facts.camera {
        missing.push(THE_CAMERA);
    }
    missing
}

/// What is awaited before the camera goes up: the server (not joined yet), the story, the look, the
/// spawn (not placed) or the ground (placed, not landed). A held spawn awaits no spawn, but the
/// screen of the resource that holds it; nothing of either once a resource ended the screen.
pub(crate) fn unready(facts: &Facts) -> Vec<&'static str> {
    let mut missing = Vec::new();
    if !facts.joined {
        missing.push("the server");
    }
    if !facts.isolated {
        missing.push("the story");
    }
    if facts.look_busy {
        missing.push("the look");
    }
    if facts.ended {
        return missing;
    }
    if facts.spawn_held {
        if facts.shows.is_none() {
            missing.push(ITS_SCREEN);
        }
    } else if !facts.spawn_placed {
        missing.push(THE_SPAWN);
    } else if !facts.spawn_landed {
        missing.push("the ground");
    }
    missing
}

/// What ended the wait, in the words of the log, once nothing is awaited any more.
pub(crate) fn ended_by(facts: &Facts) -> &'static str {
    match facts.shows {
        _ if facts.ended => "a resource that ended the loading screen",
        _ if !facts.spawn_held => "the spawn",
        Some(Shows::Page) => "a page that took the focus",
        Some(Shows::Camera) => "a resource's camera",
        None => "the time limit: no page took the focus and no resource showed a camera",
    }
}

impl Rule {
    pub(crate) const fn new() -> Self {
        Self {
            stage: Stage::Loading,
            observed: false,
            seen_up: false,
            asked_at: None,
            joined_at: None,
            alone: None,
        }
    }

    /// The hold armed again for a switch to another server, at `now`: the switch's cover is up
    /// and the game has nothing more to ask, so the wait for the story, the look and the spawn
    /// starts at once, with the same limit.
    pub(crate) const fn for_switch(now: Instant) -> Self {
        Self {
            stage: Stage::Loading,
            observed: true,
            seen_up: true,
            asked_at: Some(now),
            joined_at: None,
            alone: None,
        }
    }

    pub(crate) fn stage(&self) -> Stage {
        self.stage
    }

    /// When the game asked to take its loading screen down, once it has.
    pub(crate) fn asked_at(&self) -> Option<Instant> {
        self.asked_at
    }

    /// When the game asked and the server had let the player in, once both happened: the
    /// later of the two.
    pub(crate) fn ready_since(&self) -> Option<Instant> {
        Some(self.asked_at?.max(self.joined_at?))
    }

    /// Note the ask: the gate's, or the screen seen down after it was up (or, without the gate,
    /// down at the very first frame: nothing was ever up). With the gate, a first reading of
    /// down is not believed: ending the story before the game asked would keep its world down.
    fn note_ask(&mut self, facts: &Facts, now: Instant) {
        let first = !self.observed;
        self.observed = true;
        self.seen_up |= facts.screen_up;
        let down = !facts.screen_up && (self.seen_up || (first && !facts.gate));
        if self.asked_at.is_none() && (facts.asked || down) {
            self.asked_at = Some(now);
        }
    }

    /// Whether the one thing still in `missing` was awaited alone for as long as it may be, at `now`.
    fn is_over_alone(&mut self, missing: &[&'static str], now: Instant) -> bool {
        let (what, limit) = match missing {
            [ITS_SCREEN] => (ITS_SCREEN, SHOWS_LIMIT),
            [THE_SPAWN] => (THE_SPAWN, NO_SPAWN_LIMIT),
            _ => {
                self.alone = None;
                return false;
            }
        };
        let since = match self.alone {
            Some((before, since)) if before == what => since,
            _ => now,
        };
        self.alone = Some((what, since));
        now.saturating_duration_since(since) >= limit
    }

    /// One frame. Once shown, it stays shown and every later frame waits.
    pub(crate) fn step(&mut self, facts: Facts, now: Instant) -> Step {
        if self.stage == Stage::Shown {
            return Step::Wait;
        }
        self.note_ask(&facts, now);
        if facts.joined {
            self.joined_at.get_or_insert(now);
        }
        let Some(asked) = self.asked_at else {
            return Step::Wait;
        };
        if !facts.gate {
            let waited = now.saturating_duration_since(asked);
            self.stage = Stage::Shown;
            return Step::Release { waited };
        }
        // Not in yet: the screen waits for the server, however long, and the limit with it.
        let Some(ready) = self.ready_since() else {
            return Step::Wait;
        };
        let waited = now.saturating_duration_since(ready);
        let mut missing = missing(&facts);
        let over = self.is_over_alone(&missing, now);
        if over && missing == [ITS_SCREEN] {
            missing.clear();
        }
        if missing.is_empty() {
            self.stage = Stage::Shown;
            Step::Release { waited }
        } else if over || waited >= JOIN_HOLD_LIMIT {
            self.stage = Stage::Shown;
            Step::ReleaseLate { waited, missing }
        } else {
            Step::Wait
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The loading screen held and up, nothing ready yet.
    fn held() -> Facts {
        Facts {
            joined: true,
            gate: true,
            screen_up: true,
            camera: true,
            ..Facts::default()
        }
    }

    fn ready() -> Facts {
        Facts {
            asked: true,
            isolated: true,
            spawn_placed: true,
            spawn_landed: true,
            ..held()
        }
    }

    #[test]
    fn stays_loading_until_the_game_asks_and_each_fact_holds() {
        let start = Instant::now();
        let mut rule = Rule::new();
        assert_eq!(rule.step(held(), start), Step::Wait);
        assert_eq!(rule.asked_at(), None);
        let asked = Facts {
            asked: true,
            ..held()
        };
        let at = start + Duration::from_secs(1);
        assert_eq!(rule.step(asked, at), Step::Wait);
        assert_eq!(rule.asked_at(), Some(at));
        for not in [
            Facts {
                isolated: false,
                ..ready()
            },
            Facts {
                look_busy: true,
                ..ready()
            },
            Facts {
                spawn_placed: false,
                spawn_landed: false,
                ..ready()
            },
            Facts {
                spawn_landed: false,
                ..ready()
            },
        ] {
            assert_eq!(rule.step(not, at + Duration::from_secs(2)), Step::Wait);
            assert_eq!(rule.stage(), Stage::Loading);
        }
        assert_eq!(
            rule.step(ready(), at + Duration::from_secs(3)),
            Step::Release {
                waited: Duration::from_secs(3)
            }
        );
        assert_eq!(rule.stage(), Stage::Shown);
    }

    #[test]
    fn the_camera_is_awaited_last_and_the_screen_stays_for_it() {
        let start = Instant::now();
        let mut rule = Rule::new();
        let without = Facts {
            camera: false,
            ..ready()
        };
        assert_eq!(missing(&without), [THE_CAMERA]);
        let busy = Facts {
            look_busy: true,
            ..without
        };
        assert_eq!(missing(&busy), ["the look"], "it does not go up yet");
        assert_eq!(rule.step(without, start), Step::Wait);
        let waited = Duration::from_secs(4);
        assert_eq!(rule.step(ready(), start + waited), Step::Release { waited });
    }

    fn held_spawn() -> Facts {
        Facts {
            spawn_placed: false,
            spawn_landed: false,
            spawn_held: true,
            ..ready()
        }
    }

    #[test]
    fn a_held_spawn_releases_once_a_page_has_the_focus_or_a_camera_shows() {
        let start = Instant::now();
        let waited = Duration::from_secs(1);
        for (shows, by) in [
            (Shows::Page, "a page that took the focus"),
            (Shows::Camera, "a resource's camera"),
        ] {
            let mut rule = Rule::new();
            assert_eq!(rule.step(held_spawn(), start), Step::Wait);
            let shown = Facts {
                shows: Some(shows),
                ..held_spawn()
            };
            assert_eq!(rule.step(shown, start + waited), Step::Release { waited });
            assert_eq!(ended_by(&shown), by);
        }
    }

    #[test]
    fn a_resource_ends_it_before_the_spawn_but_not_before_the_story_is_over() {
        let start = Instant::now();
        let mut rule = Rule::new();
        let early = Facts {
            isolated: false,
            spawn_placed: false,
            spawn_landed: false,
            ended: true,
            ..ready()
        };
        assert_eq!(rule.step(early, start), Step::Wait);
        assert_eq!(missing(&early), ["the story"]);
        let over = Facts {
            isolated: true,
            ..early
        };
        assert!(matches!(rule.step(over, start), Step::Release { .. }));
        assert_eq!(ended_by(&over), "a resource that ended the loading screen");
    }

    #[test]
    fn a_held_spawn_that_shows_nothing_is_waited_for_until_its_limit() {
        let start = Instant::now();
        let mut rule = Rule::new();
        assert_eq!(rule.step(held_spawn(), start), Step::Wait);
        let just_before = start + SHOWS_LIMIT - Duration::from_millis(1);
        assert_eq!(rule.step(held_spawn(), just_before), Step::Wait);
        assert_eq!(
            rule.step(held_spawn(), start + SHOWS_LIMIT),
            Step::Release {
                waited: SHOWS_LIMIT
            }
        );
        assert!(ended_by(&held_spawn()).starts_with("the time limit"));
    }

    #[test]
    fn a_spawn_nobody_orders_is_not_waited_for_as_long_as_one_that_lands() {
        let start = Instant::now();
        let mut rule = Rule::new();
        let nobody = Facts {
            spawn_placed: false,
            spawn_landed: false,
            ..ready()
        };
        // While the look is made as well, the spawn's own time does not run.
        let busy = Facts {
            look_busy: true,
            ..nobody
        };
        assert_eq!(rule.step(busy, start), Step::Wait);
        let alone = start + Duration::from_secs(5);
        assert_eq!(rule.step(nobody, alone), Step::Wait);
        let just_before = alone + NO_SPAWN_LIMIT - Duration::from_millis(1);
        assert_eq!(rule.step(nobody, just_before), Step::Wait);
        // Ordered in time: the ground there has the whole limit.
        let mut ordered = rule;
        let landing = Facts {
            spawn_placed: true,
            ..nobody
        };
        assert_eq!(ordered.step(landing, just_before), Step::Wait);
        assert_eq!(ordered.step(landing, alone + NO_SPAWN_LIMIT), Step::Wait);
        assert_eq!(
            rule.step(nobody, alone + NO_SPAWN_LIMIT),
            Step::ReleaseLate {
                waited: Duration::from_secs(5) + NO_SPAWN_LIMIT,
                missing: vec![THE_SPAWN],
            }
        );
    }

    #[test]
    fn without_a_hold_what_a_resource_shows_does_not_end_the_wait_for_the_spawn() {
        let shown = Facts {
            spawn_held: false,
            shows: Some(Shows::Page),
            ..held_spawn()
        };
        assert_eq!(Rule::new().step(shown, Instant::now()), Step::Wait);
        assert_eq!(ended_by(&ready()), "the spawn");
    }

    #[test]
    fn the_limit_releases_and_names_what_is_missing() {
        let start = Instant::now();
        let mut rule = Rule::new();
        let placed = Facts {
            look_busy: true,
            spawn_landed: false,
            ..ready()
        };
        assert_eq!(rule.step(placed, start), Step::Wait);
        assert_eq!(
            rule.step(placed, start + JOIN_HOLD_LIMIT - Duration::from_millis(1)),
            Step::Wait
        );
        assert_eq!(
            rule.step(placed, start + JOIN_HOLD_LIMIT),
            Step::ReleaseLate {
                waited: JOIN_HOLD_LIMIT,
                missing: vec!["the look", "the ground"],
            }
        );
        let nothing = Facts {
            asked: true,
            ..held()
        };
        assert_eq!(missing(&nothing), vec!["the story", "the spawn"]);
    }

    #[test]
    fn not_joined_never_releases_and_the_limit_counts_from_the_join() {
        let start = Instant::now();
        let mut rule = Rule::new();
        let waiting = Facts {
            joined: false,
            ..ready()
        };
        assert_eq!(missing(&waiting), vec!["the server"]);
        for minutes in [0, 1, 10, 60] {
            let at = start + Duration::from_secs(minutes * 60);
            assert_eq!(rule.step(waiting, at), Step::Wait);
        }
        assert_eq!(rule.ready_since(), None);
        // Let in an hour later, with the look still being made: the limit starts now.
        let joined = start + Duration::from_secs(3600);
        let busy = Facts {
            look_busy: true,
            ..ready()
        };
        assert_eq!(rule.step(busy, joined), Step::Wait);
        assert_eq!(rule.ready_since(), Some(joined));
        assert_eq!(
            rule.step(busy, joined + JOIN_HOLD_LIMIT - Duration::from_millis(1)),
            Step::Wait
        );
        assert!(matches!(
            rule.step(busy, joined + JOIN_HOLD_LIMIT),
            Step::ReleaseLate { waited, .. } if waited == JOIN_HOLD_LIMIT
        ));
    }

    #[test]
    fn released_once_only() {
        let start = Instant::now();
        let mut rule = Rule::new();
        assert!(matches!(rule.step(ready(), start), Step::Release { .. }));
        for later in 1..4 {
            assert_eq!(
                rule.step(ready(), start + Duration::from_secs(later)),
                Step::Wait
            );
        }
        assert_eq!(rule.stage(), Stage::Shown);
    }

    #[test]
    fn without_the_gate_only_the_screen_going_down_counts() {
        let start = Instant::now();
        let mut rule = Rule::new();
        let up = Facts {
            screen_up: true,
            ..Facts::default()
        };
        assert_eq!(rule.step(up, start), Step::Wait);
        assert_eq!(rule.step(up, start + Duration::from_secs(5)), Step::Wait);
        let down = start + Duration::from_secs(9);
        assert_eq!(
            rule.step(Facts::default(), down),
            Step::Release {
                waited: Duration::ZERO
            },
            "nothing to wait for: the game took the screen down itself"
        );
        assert_eq!(rule.asked_at(), Some(down));
    }

    #[test]
    fn with_the_gate_a_first_reading_of_down_is_no_ask() {
        let start = Instant::now();
        let mut rule = Rule::new();
        let down = Facts {
            gate: true,
            ..Facts::default()
        };
        assert_eq!(rule.step(down, start), Step::Wait);
        assert_eq!(rule.asked_at(), None);
    }

    #[test]
    fn a_screen_down_at_the_first_frame_holds_nothing() {
        let start = Instant::now();
        let mut rule = Rule::new();
        assert!(matches!(
            rule.step(Facts::default(), start),
            Step::Release { .. }
        ));
        assert_eq!(rule.asked_at(), Some(start));
    }

    #[test]
    fn a_switch_waits_for_the_spawn_from_the_moment_it_joined() {
        let start = Instant::now();
        let mut rule = Rule::for_switch(start);
        assert_eq!(rule.asked_at(), Some(start));
        let not_landed = Facts {
            spawn_landed: false,
            ..ready()
        };
        assert_eq!(rule.step(not_landed, start), Step::Wait);
        let at = start + Duration::from_secs(2);
        assert_eq!(
            rule.step(ready(), at),
            Step::Release {
                waited: Duration::from_secs(2)
            }
        );
        assert_eq!(rule.stage(), Stage::Shown);
        // The limit counts from the join, seen in the first step.
        let mut late = Rule::for_switch(start);
        assert_eq!(late.step(not_landed, start), Step::Wait);
        assert!(matches!(
            late.step(not_landed, start + JOIN_HOLD_LIMIT),
            Step::ReleaseLate { .. }
        ));
    }
}
