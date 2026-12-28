// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether the player's story can be left now: what is read of the game before anything is placed in it
//! ([`before`]), and what the framework's first frames ask it ([`in_control`]).

use std::time::{Duration, Instant};

use romevi_game::image::Image;
use romevi_game::story::{self, Readiness};
use romevi_game::ui::open_screens;
use romevi_game::ui::pause::close;
use romevi_game::{player, saves, script};

use crate::game::{Game, native};
use crate::platform::host::{self, Role};
use crate::platform::{self_check, settings};

/// Why a join from single player is a restart, as the launcher is told: it says one short sentence for
/// each it knows.
pub(crate) const WHY_OFF: &str = "off";
pub(crate) const WHY_MODS: &str = "mods";
pub(crate) const WHY_MISSION: &str = "mission";
pub(crate) const WHY_STARTING: &str = "starting";
pub(crate) const WHY_SAVES_FOLDER: &str = "saves-folder";
pub(crate) const WHY_GAME: &str = "game";

/// What the running game must have before anything is placed in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Before {
    /// The development switch.
    pub(crate) on: bool,
    /// The run is single player as it should be, in a runtime where the framework hosts itself.
    pub(crate) single_player: bool,
    /// Whether ROME VI is the only mod; none until it was looked.
    pub(crate) alone: Option<bool>,
    /// The game's build is known, and an earlier try did not show that it cannot be done.
    pub(crate) can: bool,
    pub(crate) story: Story,
    pub(crate) mission: bool,
}

/// The signs of a story that runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Story {
    /// The game makes its scripts the way the framework knows. This is asked outside the game's frame,
    /// so not by what is true only inside one ([`script::game_ready`]).
    pub(crate) up: bool,
    /// The player is in the world.
    pub(crate) player: bool,
    /// The story's own script runs.
    pub(crate) script: bool,
    /// A story is being loaded, or that cannot be read.
    pub(crate) loading: bool,
}

impl Story {
    fn read(image: &'static Image) -> Self {
        Self {
            up: script::factory_known(image),
            player: player::local(image).is_some(),
            script: script::host(image).is_some(),
            loading: saves::load_pending(image),
        }
    }

    fn runs(self) -> bool {
        self.up && self.player && self.script && !self.loading
    }
}

impl Before {
    /// Why the join has to be a restart; none when it needs none.
    pub(crate) fn why_not(self) -> Option<&'static str> {
        if !self.on {
            Some(WHY_OFF)
        } else if !self.single_player {
            Some(WHY_SAVES_FOLDER)
        } else if self.alone != Some(true) {
            Some(WHY_MODS)
        } else if !self.can {
            Some(WHY_GAME)
        } else if !self.story.runs() {
            Some(WHY_STARTING)
        } else if self.mission {
            Some(WHY_MISSION)
        } else {
            None
        }
    }
}

/// What the game says now, read from its memory alone. `failed`: an earlier join could not be made in
/// this game run.
pub(crate) fn before(failed: bool) -> Before {
    let image = Image::get();
    Before {
        on: settings::switch(settings::JOIN_IN_PLACE),
        single_player: host::other_runtime().is_some() && host::current() == Role::Idle,
        alone: self_check::report().map(|report| report.clean()),
        can: image.is_some() && !failed,
        story: image.map(Story::read).unwrap_or_default(),
        mission: image.is_none_or(story::on_a_mission),
    }
}

/// How long nothing may have spoken against a join before one is offered: while a story comes up, its signs
/// change from one second to the next.
const OFFERED_AFTER: Duration = Duration::from_secs(10);

/// What the game said over time, before anything is placed in it.
#[derive(Debug)]
pub(crate) struct Offer {
    last: Option<Before>,
    /// Since when nothing has spoken against it.
    free_since: Option<Instant>,
}

impl Offer {
    pub(crate) const fn new() -> Self {
        Self {
            last: None,
            free_since: None,
        }
    }

    /// Why the join has to be a restart at `now`; none when it needs none. Each change of what the game
    /// says is told in the log.
    pub(crate) fn why_not(&mut self, before: Before, now: Instant) -> Option<&'static str> {
        if self.last != Some(before) {
            tracing::info!("join in place: the game says {before:?}");
            self.last = Some(before);
        }
        if let Some(why) = before.why_not() {
            self.free_since = None;
            return Some(why);
        }
        let since = *self.free_since.get_or_insert(now);
        (now.saturating_duration_since(since) < OFFERED_AFTER).then_some(WHY_STARTING)
    }
}

/// Whether one of the game's own menus is open, which pauses it.
pub(crate) fn menu_open() -> bool {
    Image::get().is_some_and(|image| open_screens::now(image).menu)
}

/// Close the game's pause menu, its map and its settings for the player, if one is open. From any thread.
pub(crate) fn close_menus() {
    let closed = Image::get().map_or(0, close::menus);
    if closed > 0 {
        tracing::info!("join in place: {closed} of the game's menus asked to close");
    }
}

/// How long the player must have been in control without a break.
const STEADY: Duration = Duration::from_millis(500);

/// What speaks against leaving the story, asked once a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Now {
    pub(crate) readiness: Readiness,
    pub(crate) cutscene: bool,
    pub(crate) mission: bool,
    pub(crate) menu: bool,
    pub(crate) loading: bool,
}

impl Now {
    /// Asks the game.
    ///
    /// # Safety
    /// Inside the framework's script scope, with the natives of [`story::REQUIRED`] verified.
    pub(crate) unsafe fn ask(game: &Game) -> Now {
        let image = game.image();
        Now {
            // SAFETY: the caller's promise.
            readiness: unsafe { story::readiness(image) },
            cutscene: game.bool(native!("_IS_CUTSCENE_PLAYING"), &[]),
            mission: story::on_a_mission(image),
            menu: open_screens::now(image).menu,
            loading: saves::load_pending(image),
        }
    }

    /// Whether the player is in control of their story and nothing is under way in it.
    fn calm(&self) -> bool {
        self.readiness.ready() && !self.cutscene && !self.mission && !self.menu && !self.loading
    }

    /// What is waited for before the story can be left, in words for the player; none when nothing is.
    pub(crate) fn waits_for(&self) -> Option<&'static str> {
        if self.calm() {
            None
        } else if self.cutscene {
            Some("Waiting for the scene to end")
        } else {
            Some("Waiting until you are in control")
        }
    }

    /// Why the player's story could not be left, in words for them.
    pub(crate) fn words(&self) -> &'static str {
        if self.menu {
            "Close the game's menu, then join again."
        } else if self.mission {
            "You are in a mission. Finish it or leave it, then join again."
        } else {
            "The game was busy with a scene. Join again when you can move."
        }
    }
}

/// Whether the player has been in control for long enough.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Control {
    since: Option<Instant>,
}

impl Control {
    pub(crate) fn steady(&mut self, now: &Now, at: Instant) -> bool {
        if !now.calm() {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(at);
        at.saturating_duration_since(since) >= STEADY
    }
}

#[cfg(test)]
mod tests {
    use romevi_game::player::Pose;

    use super::*;

    const FREE: Before = Before {
        on: true,
        single_player: true,
        alone: Some(true),
        can: true,
        story: Story {
            up: true,
            player: true,
            script: true,
            loading: false,
        },
        mission: false,
    };

    #[test]
    fn a_join_is_offered_only_once_the_story_has_run_for_a_while() {
        let start = Instant::now();
        let mut offer = Offer::new();
        let loading = Before {
            story: Story {
                loading: true,
                ..FREE.story
            },
            ..FREE
        };
        assert_eq!(offer.why_not(loading, start), Some(WHY_STARTING));
        // Right for a second, and wrong again.
        let second = Duration::from_secs(1);
        assert_eq!(offer.why_not(FREE, start + second), Some(WHY_STARTING));
        assert_eq!(
            offer.why_not(loading, start + second * 2),
            Some(WHY_STARTING)
        );
        // The wait begins anew, and ends.
        let free = start + second * 3;
        assert_eq!(offer.why_not(FREE, free), Some(WHY_STARTING));
        let almost = free + OFFERED_AFTER - second;
        assert_eq!(offer.why_not(FREE, almost), Some(WHY_STARTING));
        assert_eq!(offer.why_not(FREE, free + OFFERED_AFTER), None);
        // A reason of its own is said at once.
        let mission = Before {
            mission: true,
            ..FREE
        };
        assert_eq!(
            offer.why_not(mission, free + OFFERED_AFTER),
            Some(WHY_MISSION)
        );
    }

    #[test]
    fn only_a_free_story_of_a_game_without_other_mods_is_left_without_a_restart() {
        assert_eq!(FREE.why_not(), None);
        let not = [
            (Before { on: false, ..FREE }, WHY_OFF),
            (
                Before {
                    single_player: false,
                    ..FREE
                },
                WHY_SAVES_FOLDER,
            ),
            (
                Before {
                    alone: Some(false),
                    ..FREE
                },
                WHY_MODS,
            ),
            // Not looked yet: as if there were some.
            (
                Before {
                    alone: None,
                    ..FREE
                },
                WHY_MODS,
            ),
            (Before { can: false, ..FREE }, WHY_GAME),
            (
                Before {
                    story: Story::default(),
                    ..FREE
                },
                WHY_STARTING,
            ),
            (
                Before {
                    mission: true,
                    ..FREE
                },
                WHY_MISSION,
            ),
        ];
        for (before, why) in not {
            assert_eq!(before.why_not(), Some(why), "{before:?}");
        }
    }

    fn calm() -> Now {
        Now {
            readiness: Readiness {
                pose: Some(Pose {
                    position: [1.0, 2.0, 3.0],
                    heading: 0.0,
                }),
                position: Some([1.0, 2.0, 3.0]),
                active: true,
                playing: true,
                held: false,
                screen_taken: false,
            },
            ..Now::default()
        }
    }

    #[test]
    fn control_has_to_last_and_a_break_starts_the_wait_again() {
        let start = Instant::now();
        let mut control = Control::default();
        assert!(!control.steady(&calm(), start));
        for disturbed in [
            Now {
                cutscene: true,
                ..calm()
            },
            Now {
                mission: true,
                ..calm()
            },
            Now {
                menu: true,
                ..calm()
            },
            Now {
                loading: true,
                ..calm()
            },
            Now::default(),
        ] {
            assert!(!control.steady(&disturbed, start + STEADY));
            assert!(!control.steady(&calm(), start + STEADY));
        }
        assert!(control.steady(&calm(), start + STEADY * 2));
    }
}
