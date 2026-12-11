//! Apply replicated actors on the title thread after its world has loaded.
//!
//! The server chooses which players this client sees: a player near the
//! local avatar arrives with its motion, one out of range is listed without
//! it. So the title shows exactly the players that carry a pose, and retires
//! the replica of any player that stops carrying one.

use std::collections::BTreeMap;

use crate::{Motion, PlayerId, Role, StoryCharacter, StoryState, Transform};

use super::{Frame, SessionId};

/// Operations of a specific title's gameplay thread. Handles are local to
/// that title and never appear in a packet.
///
/// Implementations must make a repeated delete of a retired handle harmless
/// and must leave no actor behind if creation fails.
pub trait World {
    type Actor: Copy;
    type Error;

    /// A guest stays out of the replicated world until the host's checkpoint
    /// is loaded. Returning false lets the next tick continue the transition.
    fn follow_story(&mut self, story: StoryState) -> Result<bool, Self::Error>;

    fn spawn_guest(
        &mut self,
        player: PlayerId,
        spawn: GuestSpawn,
    ) -> Result<Self::Actor, Self::Error>;
    fn move_guest(&mut self, actor: Self::Actor, pose: Transform) -> Result<(), Self::Error>;
    fn remove_guest(&mut self, actor: Self::Actor) -> Result<(), Self::Error>;

    /// False when the engine has already retired the handle or reused its slot.
    fn guest_is_alive(&self, _actor: Self::Actor) -> bool {
        true
    }
}

#[derive(Clone, Copy)]
pub struct GuestSpawn {
    pub pose: Transform,
    pub character: Option<StoryCharacter>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apply {
    WaitingForHost,
    LoadingStory,
    StaleFrame,
    Active,
}

struct Guest<Actor> {
    actor: Actor,
    sample: Motion,
}

pub struct Actors<Actor> {
    world: Option<(SessionId, u64)>,
    revision: Option<u64>,
    guests: BTreeMap<PlayerId, Guest<Actor>>,
}

impl<Actor: Copy> Default for Actors<Actor> {
    fn default() -> Self {
        Self {
            world: None,
            revision: None,
            guests: BTreeMap::new(),
        }
    }
}

impl<Actor: Copy> Actors<Actor> {
    /// Apply the most recent session frame. Skip the tick if the worker has
    /// temporarily locked its mailbox.
    pub fn apply<W: World<Actor = Actor>>(
        &mut self,
        world: &mut W,
        frame: &Frame,
    ) -> Result<Apply, W::Error> {
        let state = &frame.snapshot;
        let world_id = (frame.session, state.world_epoch);
        if self.world.is_some_and(|applied| {
            world_id < applied
                || (world_id == applied
                    && self
                        .revision
                        .is_some_and(|revision| state.revision < revision))
        }) {
            return Ok(Apply::StaleFrame);
        }
        if self.world != Some(world_id) {
            self.disconnect(world)?;
            self.world = Some(world_id);
        }

        if let Some(story) = state.story
            && frame.role == Role::Guest
        {
            if !state.players.iter().any(|player| player.role == Role::Host) {
                self.remove_missing(world, |_| false)?;
                self.revision = Some(state.revision);
                return Ok(Apply::WaitingForHost);
            }
            if !world.follow_story(story)? {
                self.remove_missing(world, |_| false)?;
                self.revision = Some(state.revision);
                return Ok(Apply::LoadingStory);
            }
        }

        self.guests.retain(|_, guest| world.guest_is_alive(guest.actor));
        self.remove_missing(world, |id| {
            state.players.iter().any(|player| {
                player.id == id
                    && player.id != frame.local_player
                    && player
                        .motion
                        .and_then(|sample| sample.transform)
                        .is_some()
            })
        })?;

        for player in &state.players {
            if player.id == frame.local_player {
                continue;
            }
            let Some(sample) = player.motion else {
                continue;
            };
            let Some(pose) = sample.transform else {
                continue;
            };

            match self.guests.entry(player.id) {
                std::collections::btree_map::Entry::Vacant(slot) => {
                    let character = match state.story {
                        Some(story) => {
                            let Some(character) = story.character(player.role) else {
                                continue;
                            };
                            Some(character)
                        }
                        None => None,
                    };
                    let spawn = GuestSpawn { pose, character };
                    let actor = world.spawn_guest(player.id, spawn)?;
                    slot.insert(Guest { actor, sample });
                }
                std::collections::btree_map::Entry::Occupied(mut slot) => {
                    let guest = slot.get_mut();
                    if sample.is_newer_than(guest.sample) {
                        if guest.sample.transform != Some(pose) {
                            world.move_guest(guest.actor, pose)?;
                        }
                        guest.sample = sample;
                    }
                }
            }
        }
        self.revision = Some(state.revision);
        Ok(Apply::Active)
    }

    /// The title calls this when leaving the lobby or unloading its world.
    pub fn disconnect<W: World<Actor = Actor>>(&mut self, world: &mut W) -> Result<(), W::Error> {
        self.remove_missing(world, |_| false)?;
        self.world = None;
        self.revision = None;
        Ok(())
    }

    fn remove_missing<W: World<Actor = Actor>>(
        &mut self,
        world: &mut W,
        present: impl Fn(PlayerId) -> bool,
    ) -> Result<(), W::Error> {
        let mut removal = Ok(());
        self.guests.retain(|id, guest| {
            if removal.is_err() || present(*id) {
                return true;
            }
            removal = world.remove_guest(guest.actor);
            removal.is_err()
        });
        removal
    }
}

#[cfg(test)]
mod removal_tests;

#[cfg(test)]
mod tests {
    use std::{convert::Infallible, sync::Arc};

    use super::*;
    use crate::{Mode, Player, Snapshot, StoryCheckpoint};

    #[derive(Default)]
    struct Engine {
        story_ready: bool,
        actors: BTreeMap<PlayerId, Transform>,
        moves: usize,
    }

    impl World for Engine {
        type Actor = PlayerId;
        type Error = Infallible;

        fn follow_story(&mut self, _: StoryState) -> Result<bool, Self::Error> {
            Ok(self.story_ready)
        }

        fn spawn_guest(
            &mut self,
            player: PlayerId,
            spawn: GuestSpawn,
        ) -> Result<PlayerId, Self::Error> {
            assert!(self.actors.insert(player, spawn.pose).is_none());
            Ok(player)
        }

        fn move_guest(&mut self, actor: PlayerId, pose: Transform) -> Result<(), Self::Error> {
            assert!(self.actors.insert(actor, pose).is_some());
            self.moves += 1;
            Ok(())
        }

        fn remove_guest(&mut self, actor: PlayerId) -> Result<(), Self::Error> {
            self.actors.retain(|id, _| *id != actor);
            Ok(())
        }

        fn guest_is_alive(&self, actor: PlayerId) -> bool {
            self.actors.contains_key(&actor)
        }
    }

    fn pose(x: f32) -> Transform {
        Transform::new([x, 0.0, 0.0], 0.0).expect("a finite test pose")
    }

    fn frame(epoch: u64, sequence: u32, x: f32) -> Frame {
        let local = PlayerId(1);
        Frame {
            session: SessionId(1),
            role: Role::Guest,
            local_player: local,
            snapshot: Arc::new(Snapshot {
                mode: Mode::Story,
                revision: u64::from(sequence),
                world_epoch: epoch,
                capacity: 2,
                story: Some(StoryState {
                    checkpoint: Some(StoryCheckpoint { mission: 4, checkpoint: 2 }),
                    characters: [Some(StoryCharacter::Jason), Some(StoryCharacter::Jason)],
                    ..StoryState::default()
                }),
                players: vec![
                    Player {
                        id: local,
                        role: Role::Guest,
                        name: "local".into(),
                        motion: None,
                    },
                    Player {
                        id: PlayerId(2),
                        role: Role::Host,
                        name: "host".into(),
                        motion: Some(Motion {
                            sequence,
                            transform: Some(pose(x)),
                        }),
                    },
                ],
                hostiles: Vec::new(),
                police_by: None,
                wounds: Vec::new(),
                events: Vec::new(),
            }),
        }
    }

    #[test]
    fn guest_waits_for_the_host_story_before_spawning() {
        let mut engine = Engine::default();
        let mut actors = Actors::default();

        assert_eq!(
            actors.apply(&mut engine, &frame(1, 1, 10.0)),
            Ok(Apply::LoadingStory)
        );
        assert!(engine.actors.is_empty());
    }

    #[test]
    fn an_old_world_frame_cannot_restore_an_avatar() {
        let mut engine = Engine {
            story_ready: true,
            ..Engine::default()
        };
        let mut actors = Actors::default();
        actors
            .apply(&mut engine, &frame(1, 1, 10.0))
            .expect("first world");
        actors
            .apply(&mut engine, &frame(2, 2, 20.0))
            .expect("new world");

        assert_eq!(
            actors.apply(&mut engine, &frame(1, 1, 10.0)),
            Ok(Apply::StaleFrame)
        );
        assert_eq!(engine.actors.get(&PlayerId(2)), Some(&pose(20.0)));
        assert_eq!(engine.moves, 0);
    }

    #[test]
    fn host_tracks_one_actor_per_shown_guest_and_retires_it() {
        let mut engine = Engine::default();
        let mut actors = Actors::default();
        let local = |mut frame: Frame| {
            frame.role = Role::Host;
            Arc::make_mut(&mut frame.snapshot).players[1].role = Role::Guest;
            frame
        };
        // The server sends a player out of range without its motion.
        let out_of_range = |mut frame: Frame| {
            Arc::make_mut(&mut frame.snapshot).players[1].motion = None;
            frame
        };
        for (sequence, x) in [(1, 10.0), (2, 10.0), (3, 11.0)] {
            assert_eq!(
                actors.apply(&mut engine, &local(frame(1, sequence, x))),
                Ok(Apply::Active)
            );
        }
        assert_eq!(engine.actors.get(&PlayerId(2)), Some(&pose(11.0)));
        assert_eq!(engine.moves, 1);

        engine.actors.clear();
        assert_eq!(
            actors.apply(&mut engine, &local(frame(1, 3, 11.0))),
            Ok(Apply::Active)
        );
        assert_eq!(engine.actors.get(&PlayerId(2)), Some(&pose(11.0)));

        assert_eq!(
            actors.apply(&mut engine, &out_of_range(local(frame(1, 4, 97.0)))),
            Ok(Apply::Active)
        );
        assert!(engine.actors.is_empty());

        assert_eq!(
            actors.apply(&mut engine, &local(frame(1, 5, 15.0))),
            Ok(Apply::Active)
        );
        assert_eq!(engine.actors.get(&PlayerId(2)), Some(&pose(15.0)));
        assert_eq!(actors.disconnect(&mut engine), Ok(()));
        assert!(engine.actors.is_empty());
    }
}
