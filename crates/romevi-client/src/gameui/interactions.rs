// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The interactions the server sent, made and taken away in the game as the player comes near
//! them and leaves, and their presses turned into reports, without the game: the game is a
//! [`Backend`].
//!
//! An interaction is made in the game only while its player is within its radius (and on foot
//! when it asks), and taken away a little further out, so the game shows only what is near. A
//! press is reported once, when the button has been down for the interaction's hold (at once
//! for a press); it is reported again only after the button went up. Every second each made one
//! is asked whether the game still has it; one it lost is made again.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::gameui::{Interaction, Target};

/// How much further than its radius a made interaction stays, so it does not flicker.
pub(crate) const HYSTERESIS: f32 = 0.75;
/// How often a made interaction is checked.
pub(crate) const CHECK_EVERY: Duration = Duration::from_secs(1);

/// How far an object of a model moves before its prompt is made again where it is now.
pub(crate) const MOVED: f32 = 0.1;

/// Where an interaction's target is in this game: where its prompt goes, the offset counted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Located {
    pub position: [f32; 3],
    /// This game's entity for an entity or player target.
    pub entity: Option<u128>,
}

/// What the game holds for one made interaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handle {
    /// The game's interaction manager: its id.
    Interaction(i32),
    /// A button prompt the framework shows: its handle.
    Prompt(i32),
}

/// The game, as interactions need it.
pub(crate) trait Backend {
    /// Where a target is now; none when this game does not have it. Of a model's objects, the
    /// one whose prompt is nearest the player.
    fn locate(&mut self, target: &Target) -> Option<Located>;
    /// Make an interaction in the game: with the interaction manager, or as a button prompt.
    fn make(&mut self, item: &Interaction, at: &Located, prompt: bool) -> Option<Handle>;
    fn remove(&mut self, handle: Handle);
    /// Whether the game still has it.
    fn alive(&mut self, handle: Handle) -> bool;
    /// Whether its button is down now.
    fn down(&mut self, handle: Handle) -> bool;
}

/// The player, as interactions need them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Near {
    pub position: Option<[f32; 3]>,
    pub in_vehicle: bool,
}

/// A use to report: the interaction, and for one on a model which object it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Used {
    pub id: u32,
    pub at: Option<[f32; 3]>,
}

struct Made {
    handle: Handle,
    /// For one on a model, where the object's prompt was made.
    at: Option<[f32; 3]>,
    /// What it was made from: a change makes it again.
    item: Interaction,
    down_since: Option<Instant>,
    reported: bool,
    checked: Instant,
}

/// The interactions of one session.
#[derive(Default)]
pub(crate) struct Interactions {
    wanted: BTreeMap<u32, Interaction>,
    made: BTreeMap<u32, Made>,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let difference = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (difference[0] * difference[0] + difference[1] * difference[1] + difference[2] * difference[2])
        .sqrt()
}

/// Whether the player is within `item`'s reach of where it is (`located`); one already `made`
/// stays a little farther.
fn in_reach(item: &Interaction, located: Option<Located>, near: Near, made: bool) -> bool {
    let slack = if made { HYSTERESIS } else { 0.0 };
    match (located, near.position) {
        (Some(at), Some(position)) => {
            distance(at.position, position) <= item.radius + slack
                && !(item.on_foot && near.in_vehicle)
        }
        _ => false,
    }
}

/// Whether `made`'s button was held long enough this frame, reported once a hold.
fn held_long_enough(
    game: &mut dyn Backend,
    made: &mut Made,
    item: &Interaction,
    now: Instant,
) -> bool {
    if game.down(made.handle) {
        let since = *made.down_since.get_or_insert(now);
        // The interaction manager keeps the hold itself (its hold timing); a button
        // prompt's is measured here.
        let hold = match made.handle {
            Handle::Prompt(_) => Duration::from_millis(u64::from(item.hold)),
            Handle::Interaction(_) => Duration::ZERO,
        };
        if !made.reported && now.saturating_duration_since(since) >= hold {
            made.reported = true;
            return true;
        }
    } else {
        made.down_since = None;
        made.reported = false;
    }
    false
}

impl Interactions {
    /// What the server sent: these to add or change, those to take away.
    pub(crate) fn receive(&mut self, set: Vec<Interaction>, remove: &[u32]) {
        for id in remove {
            self.wanted.remove(id);
        }
        for item in set {
            self.wanted.insert(item.id, item);
        }
    }

    /// How many are made in the game now.
    #[cfg(test)]
    pub(crate) fn made(&self) -> usize {
        self.made.len()
    }

    /// Whether an interaction on a model is among them: the game's objects are looked at then.
    pub(crate) fn on_models(&self) -> bool {
        self.wanted
            .values()
            .any(|item| matches!(item.target, Target::Model { .. }))
    }

    /// One frame: make and take away, read the buttons. The uses, to report. `prompts`:
    /// every interaction at a place is a button prompt (the developer switch).
    pub(crate) fn step(
        &mut self,
        game: &mut dyn Backend,
        near: Near,
        now: Instant,
        prompts: bool,
    ) -> Vec<Used> {
        self.take_away_gone(game);
        let mut used = Vec::new();
        for (id, item) in &self.wanted {
            let located = game.locate(&item.target);
            let in_reach = in_reach(item, located, near, self.made.contains_key(id));
            // Changed by the server, or lost by the game: taken away, made again below.
            let stale = self.made.get_mut(id).is_some_and(|made| {
                if made.item != *item {
                    return true;
                }
                // Another object of the model is nearer now, or this one moved.
                if let (Some(then), Some(now)) = (made.at, located)
                    && distance(then, now.position) > MOVED
                {
                    return true;
                }
                if now.saturating_duration_since(made.checked) >= CHECK_EVERY {
                    made.checked = now;
                    return !game.alive(made.handle);
                }
                false
            });
            if (stale || !in_reach)
                && let Some(made) = self.made.remove(id)
            {
                game.remove(made.handle);
            }
            if !in_reach {
                continue;
            }
            let Some(at) = located else {
                continue;
            };
            if !self.made.contains_key(id) {
                let prompt =
                    !item.facing || (prompts && matches!(item.target, Target::Position(_)));
                let Some(handle) = game.make(item, &at, prompt) else {
                    continue;
                };
                self.made.insert(
                    *id,
                    Made {
                        handle,
                        at: matches!(item.target, Target::Model { .. }).then_some(at.position),
                        item: item.clone(),
                        down_since: None,
                        reported: false,
                        checked: now,
                    },
                );
            }
            let Some(made) = self.made.get_mut(id) else {
                continue;
            };
            if held_long_enough(game, made, item, now) {
                used.push(Used {
                    id: *id,
                    at: made.at,
                });
            }
        }
        used
    }

    /// Those gone from the server's list: taken away.
    fn take_away_gone(&mut self, game: &mut dyn Backend) {
        let gone: Vec<u32> = self
            .made
            .keys()
            .filter(|id| !self.wanted.contains_key(id))
            .copied()
            .collect();
        for id in gone {
            if let Some(made) = self.made.remove(&id) {
                game.remove(made.handle);
            }
        }
    }

    /// Take everything away (the session ended, or the game cannot show them).
    pub(crate) fn clear(&mut self, game: &mut dyn Backend) {
        for (_, made) in std::mem::take(&mut self.made) {
            game.remove(made.handle);
        }
        self.wanted.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[derive(Default)]
    struct Fake {
        next: i32,
        live: BTreeSet<i32>,
        prompts: BTreeSet<i32>,
        down: BTreeSet<i32>,
        made: usize,
        /// Where the nearest object of the one model is.
        till: Option<[f32; 3]>,
    }

    impl Backend for Fake {
        fn locate(&mut self, target: &Target) -> Option<Located> {
            match *target {
                Target::Position(position) => Some(Located {
                    position,
                    entity: None,
                }),
                Target::Model { .. } => self.till.map(|position| Located {
                    position,
                    entity: None,
                }),
                _ => None,
            }
        }
        fn make(&mut self, _: &Interaction, _: &Located, prompt: bool) -> Option<Handle> {
            self.next += 1;
            self.made += 1;
            self.live.insert(self.next);
            if prompt {
                self.prompts.insert(self.next);
                Some(Handle::Prompt(self.next))
            } else {
                Some(Handle::Interaction(self.next))
            }
        }
        fn remove(&mut self, handle: Handle) {
            let (Handle::Interaction(id) | Handle::Prompt(id)) = handle;
            self.live.remove(&id);
        }
        fn alive(&mut self, handle: Handle) -> bool {
            let (Handle::Interaction(id) | Handle::Prompt(id)) = handle;
            self.live.contains(&id)
        }
        fn down(&mut self, handle: Handle) -> bool {
            let (Handle::Interaction(id) | Handle::Prompt(id)) = handle;
            self.down.contains(&id)
        }
    }

    fn item(id: u32, x: f32, hold: u32) -> Interaction {
        Interaction {
            id,
            target: Target::Position([x, 0.0, 0.0]),
            label: "Buy".into(),
            hold,
            radius: 1.5,
            facing: true,
            on_foot: true,
        }
    }

    fn pressed(id: u32) -> Used {
        Used { id, at: None }
    }

    fn at(x: f32) -> Near {
        Near {
            position: Some([x, 0.0, 0.0]),
            in_vehicle: false,
        }
    }

    #[test]
    fn an_interaction_is_made_only_near_its_player() {
        let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
        ui.receive(vec![item(1, 0.0, 0), item(2, 20.0, 0)], &[]);
        ui.step(&mut fake, at(1.0), now, false);
        assert_eq!(ui.made(), 1);
        // Just past the radius: kept (hysteresis); well past: taken away.
        ui.step(&mut fake, at(2.0), now, false);
        assert_eq!(fake.live.len(), 1);
        ui.step(&mut fake, at(5.0), now, false);
        assert!(fake.live.is_empty());
        // In a vehicle: not for one that asks for players on foot.
        ui.step(
            &mut fake,
            Near {
                position: Some([0.0; 3]),
                in_vehicle: true,
            },
            now,
            false,
        );
        assert!(fake.live.is_empty());
        // Taken away by the server.
        ui.step(&mut fake, at(0.0), now, false);
        assert_eq!(fake.live.len(), 1);
        ui.receive(vec![], &[1]);
        ui.step(&mut fake, at(0.0), now, false);
        assert!(fake.live.is_empty());
    }

    #[test]
    fn a_press_is_reported_once_until_the_button_goes_up() {
        let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
        ui.receive(vec![item(1, 0.0, 0)], &[]);
        assert!(ui.step(&mut fake, at(0.0), now, false).is_empty());
        let handle = *fake.live.iter().next().unwrap();
        fake.down.insert(handle);
        assert_eq!(ui.step(&mut fake, at(0.0), now, false), [pressed(1)]);
        assert!(ui.step(&mut fake, at(0.0), now, false).is_empty());
        fake.down.clear();
        ui.step(&mut fake, at(0.0), now, false);
        fake.down.insert(handle);
        assert_eq!(ui.step(&mut fake, at(0.0), now, false), [pressed(1)]);
    }

    #[test]
    fn a_prompts_hold_is_reported_after_its_time_and_not_when_let_go_early() {
        let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
        let mut prompt = item(1, 0.0, 1500);
        prompt.facing = false;
        ui.receive(vec![prompt], &[]);
        ui.step(&mut fake, at(0.0), now, false);
        let handle = *fake.live.iter().next().unwrap();
        fake.down.insert(handle);
        let ms = |ms| now + Duration::from_millis(ms);
        assert!(ui.step(&mut fake, at(0.0), ms(100), false).is_empty());
        assert!(ui.step(&mut fake, at(0.0), ms(1000), false).is_empty());
        fake.down.clear();
        assert!(ui.step(&mut fake, at(0.0), ms(1200), false).is_empty());
        fake.down.insert(handle);
        assert!(ui.step(&mut fake, at(0.0), ms(1300), false).is_empty());
        assert_eq!(ui.step(&mut fake, at(0.0), ms(2800), false), [pressed(1)]);
    }

    #[test]
    fn one_the_game_lost_or_the_server_changed_is_made_again() {
        let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
        ui.receive(vec![item(1, 0.0, 0)], &[]);
        ui.step(&mut fake, at(0.0), now, false);
        fake.live.clear();
        ui.step(&mut fake, at(0.0), now + CHECK_EVERY, false);
        assert_eq!(fake.made, 2);
        assert_eq!(fake.live.len(), 1);
        let mut changed = item(1, 0.0, 0);
        changed.label = "Sell".into();
        ui.receive(vec![changed], &[]);
        ui.step(&mut fake, at(0.0), now + CHECK_EVERY, false);
        assert_eq!(fake.made, 3);
        assert_eq!(fake.live.len(), 1);
    }

    #[test]
    fn the_button_prompt_is_used_when_facing_is_off_or_switched_on() {
        let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
        let mut anywhere = item(1, 0.0, 0);
        anywhere.facing = false;
        ui.receive(vec![anywhere, item(2, 0.5, 0)], &[]);
        ui.step(&mut fake, at(0.0), now, false);
        assert_eq!(fake.prompts.len(), 1);
        ui.clear(&mut fake);
        assert!(fake.live.is_empty());
        ui.receive(vec![item(3, 0.0, 0)], &[]);
        ui.step(&mut fake, at(0.0), now, true);
        assert_eq!(fake.prompts.len(), 2);
    }

    #[test]
    fn one_on_a_model_follows_the_nearest_object_and_says_which_was_used() {
        let (mut fake, mut ui, now) = (Fake::default(), Interactions::default(), Instant::now());
        let mut till = item(1, 0.0, 0);
        till.target = Target::Model {
            model: 7,
            offset: [0.0; 3],
        };
        assert!(!ui.on_models());
        ui.receive(vec![till], &[]);
        assert!(ui.on_models());
        // None near: nothing is made.
        ui.step(&mut fake, at(0.0), now, false);
        assert_eq!(fake.made, 0);
        fake.till = Some([1.0, 0.0, 0.0]);
        ui.step(&mut fake, at(0.0), now, false);
        ui.step(&mut fake, at(0.0), now, false);
        assert_eq!(fake.made, 1);
        // Another object is the nearest: made again there, and its place is reported.
        let other = [1.0, 0.5, 0.0];
        fake.till = Some(other);
        ui.step(&mut fake, at(0.0), now, false);
        assert_eq!((fake.made, fake.live.len()), (2, 1));
        fake.down.extend(fake.live.clone());
        let used = Used {
            id: 1,
            at: Some(other),
        };
        assert_eq!(ui.step(&mut fake, at(0.0), now, false), [used]);
        // Gone from the map here.
        fake.till = None;
        ui.step(&mut fake, at(0.0), now, false);
        assert!(fake.live.is_empty());
    }
}
