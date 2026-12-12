//! Reconcile server IDs with local engine handles without replacing on handover.
use super::{Entity, Pose, capability, link::Scene};
use std::collections::BTreeMap;
pub trait World {
    type Handle: Copy;
    type Error;
    fn capabilities(&self) -> u8;
    fn spawn(&mut self, entity: &Entity) -> Result<Self::Handle, Self::Error>;
    fn alive(&self, handle: Self::Handle) -> bool;
    fn remove(&mut self, handle: Self::Handle) -> Result<(), Self::Error>;
    fn place(&mut self, handle: Self::Handle, entity: &Entity) -> Result<(), Self::Error>;
    fn authority(
        &mut self,
        handle: Self::Handle,
        entity: &Entity,
        owned: bool,
    ) -> Result<(), Self::Error>;
    fn sample(&self, handle: Self::Handle) -> Option<Pose>;
}
struct Shown<H> {
    handle: H,
    entity: Entity,
    initialized: bool,
}
pub struct Actors<H> {
    identity: Option<(String, u64)>,
    shown: BTreeMap<u64, Shown<H>>,
}
impl<H> Default for Actors<H> {
    fn default() -> Self {
        Self {
            identity: None,
            shown: BTreeMap::new(),
        }
    }
}
#[derive(Clone, Copy)]
pub struct Observation {
    pub id: u64,
    pub generation: u64,
    pub pose: Pose,
}
pub struct Applied<E> {
    pub observations: Vec<Observation>,
    pub error: Option<E>,
}
impl<H: Copy> Actors<H> {
    pub fn disconnect<W: World<Handle = H>>(&mut self, world: &mut W) -> Result<(), W::Error> {
        let mut failure = None;
        self.shown
            .retain(|_, shown| match world.remove(shown.handle) {
                Ok(()) => false,
                Err(error) => {
                    if failure.is_none() {
                        failure = Some(error);
                    }
                    true
                }
            });
        if self.shown.is_empty() {
            self.identity = None;
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
    pub fn apply<W: World<Handle = H>>(
        &mut self,
        world: &mut W,
        scene: &Scene,
    ) -> Applied<W::Error> {
        let identity = (scene.state.world.clone(), scene.local);
        if self.identity.as_ref() != Some(&identity) {
            if let Err(error) = self.disconnect(world) {
                return Applied {
                    observations: Vec::new(),
                    error: Some(error),
                };
            }
            self.identity = Some(identity);
        }
        let wanted = scene
            .state
            .entities
            .iter()
            .filter(|entity| world.capabilities() & capability(entity.kind) != 0)
            .map(|entity| (entity.id, entity))
            .collect::<BTreeMap<_, _>>();
        let stale = self
            .shown
            .iter()
            .filter(|(id, shown)| {
                !world.alive(shown.handle)
                    || wanted.get(id).is_none_or(|entity| {
                        entity.model != shown.entity.model
                            || entity.kind != shown.entity.kind
                            || entity.driver_model != shown.entity.driver_model
                    })
            })
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        let mut failure = None;
        for id in stale {
            if let Some(shown) = self.shown.get(&id) {
                match world.remove(shown.handle) {
                    Ok(()) => {
                        self.shown.remove(&id);
                    }
                    Err(error) => {
                        if failure.is_none() {
                            failure = Some(error);
                        }
                    }
                }
            }
        }
        let mut observations = Vec::new();
        for (&id, &entity) in &wanted {
            let fresh = !self.shown.contains_key(&id);
            if fresh {
                match world.spawn(entity) {
                    Ok(handle) => {
                        self.shown.insert(
                            id,
                            Shown {
                                handle,
                                entity: entity.clone(),
                                initialized: false,
                            },
                        );
                    }
                    Err(error) => {
                        if failure.is_none() {
                            failure = Some(error);
                        }
                        continue;
                    }
                }
            }
            let Some(shown) = self.shown.get_mut(&id) else {
                continue;
            };
            // A failed retirement must never reuse the old model as the new one.
            if shown.entity.model != entity.model
                || shown.entity.kind != entity.kind
                || shown.entity.driver_model != entity.driver_model
            {
                continue;
            }
            let owned = entity.owner == Some(scene.local);
            let transition = !shown.initialized
                || shown.entity.owner != entity.owner
                || shown.entity.generation != entity.generation
                || shown.entity.task != entity.task;
            if transition || !owned && shown.entity.pose != entity.pose {
                if let Err(error) = world.place(shown.handle, entity) {
                    if failure.is_none() {
                        failure = Some(error);
                    }
                    continue;
                }
            }
            if transition {
                if let Err(error) = world.authority(shown.handle, entity, owned) {
                    if failure.is_none() {
                        failure = Some(error);
                    }
                    continue;
                }
            }
            shown.entity = entity.clone();
            shown.initialized = true;
            if owned {
                if let Some(pose) = world.sample(shown.handle).filter(Pose::valid) {
                    observations.push(Observation {
                        id,
                        generation: entity.generation,
                        pose,
                    });
                }
            }
        }
        Applied {
            observations,
            error: failure,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared_world::entities::{Kind, PEDESTRIANS, State, Task};
    #[derive(Default)]
    struct Game {
        next: u32,
        poses: BTreeMap<u32, Pose>,
        grants: Vec<(u32, bool)>,
        removed: Vec<u32>,
    }
    impl World for Game {
        type Handle = u32;
        type Error = ();
        fn capabilities(&self) -> u8 {
            PEDESTRIANS
        }
        fn spawn(&mut self, entity: &Entity) -> Result<u32, ()> {
            self.next += 1;
            self.poses.insert(self.next, entity.pose);
            Ok(self.next)
        }
        fn alive(&self, handle: u32) -> bool {
            self.poses.contains_key(&handle)
        }
        fn remove(&mut self, handle: u32) -> Result<(), ()> {
            self.removed.push(handle);
            self.poses.remove(&handle);
            Ok(())
        }
        fn place(&mut self, handle: u32, entity: &Entity) -> Result<(), ()> {
            self.poses.insert(handle, entity.pose);
            Ok(())
        }
        fn authority(&mut self, handle: u32, _: &Entity, owned: bool) -> Result<(), ()> {
            self.grants.push((handle, owned));
            Ok(())
        }
        fn sample(&self, handle: u32) -> Option<Pose> {
            self.poses.get(&handle).copied()
        }
    }
    #[test]
    fn authority_handover_keeps_handle_reports_actual_pose_and_disconnect_retires_it() {
        let mut game = Game::default();
        let mut actors = Actors::default();
        let mut scene = Scene {
            local: 1,
            state: State {
                world: "a".repeat(32),
                revision: 1,
                entities: vec![Entity {
                    id: 3,
                    kind: Kind::Pedestrian,
                    model: 7,
                    driver_model: None,
                    pose: Pose {
                        position: [0.0; 3],
                        heading: 0.0,
                        velocity: [0.0; 3],
                    },
                    task: Task::Wander,
                    owner: Some(2),
                    generation: 1,
                }],
            },
        };
        assert!(actors.apply(&mut game, &scene).observations.is_empty());
        assert_eq!(game.grants, [(1, false)]);
        scene.state.entities[0].owner = Some(1);
        scene.state.entities[0].generation = 2;
        assert!(actors.apply(&mut game, &scene).error.is_none());
        assert_eq!(game.next, 1);
        assert_eq!(game.grants, [(1, false), (1, true)]);
        game.poses.get_mut(&1).unwrap().position[0] = 1.25;
        let observed = actors.apply(&mut game, &scene).observations;
        assert_eq!(observed[0].pose.position[0], 1.25);
        assert_eq!(observed[0].generation, 2);
        // A stop/task change must update native AI without requiring handover
        // or replacing the existing actor.
        scene.state.entities[0].task = Task::Hold;
        let grants = game.grants.len();
        assert!(actors.apply(&mut game, &scene).error.is_none());
        assert_eq!(game.grants.len(), grants + 1);
        assert_eq!(game.next, 1);
        scene.state.entities[0].owner = Some(2);
        scene.state.entities[0].generation = 3;
        assert!(actors.apply(&mut game, &scene).observations.is_empty());
        assert_eq!(game.next, 1);
        assert_eq!(game.grants.last(), Some(&(1, false)));
        // A dead driver/handle still requires removal of its attached resources.
        game.poses.remove(&1);
        assert!(actors.apply(&mut game, &scene).error.is_none());
        assert_eq!(game.removed, vec![1]);
        assert_eq!(game.next, 2);
        actors.disconnect(&mut game).unwrap();
        assert!(game.poses.is_empty());
        assert_eq!(game.removed, vec![1, 2]);
    }
}
