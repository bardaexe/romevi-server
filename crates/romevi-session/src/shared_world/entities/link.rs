//! Bounded title-thread mailbox. Local handles never cross this boundary.
use super::{MAX_REPORTS, MAX_VISIBLE, Pose, Report, State, Update};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, Weak},
};
#[derive(Clone)]
pub struct Scene {
    pub local: u64,
    pub state: State,
}
struct Mailbox {
    local: u64,
    capabilities: u8,
    scene: Option<State>,
    samples: BTreeMap<u64, Report>,
    cursor: usize,
}
impl Mailbox {
    fn request(&mut self, world: &str) -> Update {
        if self
            .scene
            .as_ref()
            .is_some_and(|scene| scene.world != world)
        {
            self.scene = None;
            self.samples.clear();
            self.cursor = 0;
        }
        let count = self.samples.len();
        let start = if count == 0 { 0 } else { self.cursor % count };
        let reports = self
            .samples
            .values()
            .cycle()
            .skip(start)
            .take(count.min(MAX_REPORTS))
            .copied()
            .collect();
        self.cursor = if count == 0 {
            0
        } else {
            (start + count.min(MAX_REPORTS)) % count
        };
        Update {
            world: world.into(),
            capabilities: self.capabilities,
            reports,
        }
    }
}
pub struct Link(Arc<Mutex<Mailbox>>);
static ACTIVE: Mutex<Weak<Mutex<Mailbox>>> = Mutex::new(Weak::new());
impl Link {
    pub fn begin(local: u64) -> Self {
        let link = Self(Arc::new(Mutex::new(Mailbox {
            local,
            capabilities: 0,
            scene: None,
            samples: BTreeMap::new(),
            cursor: 0,
        })));
        *ACTIVE.lock().unwrap_or_else(|error| error.into_inner()) = Arc::downgrade(&link.0);
        link
    }
    pub fn request(&self, world: &str) -> Update {
        let mut mailbox = self.0.lock().unwrap_or_else(|error| error.into_inner());
        mailbox.request(world)
    }
    pub fn receive(&self, state: State) {
        let mut mailbox = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if mailbox.scene.as_ref().is_some_and(|previous| {
            previous.world == state.world && previous.revision > state.revision
        }) {
            return;
        }
        let local = mailbox.local;
        mailbox.samples.retain(|id, report| {
            state.entities.iter().any(|entity| {
                entity.id == *id
                    && entity.generation == report.generation
                    && entity.owner == Some(local)
            })
        });
        mailbox.scene = Some(state);
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock().unwrap_or_else(|error| error.into_inner());
        if active.ptr_eq(&Arc::downgrade(&self.0)) {
            *active = Weak::new();
        }
    }
}
fn active() -> Option<Arc<Mutex<Mailbox>>> {
    ACTIVE.try_lock().ok()?.upgrade()
}
pub fn scene() -> Option<Scene> {
    let link = active()?;
    let mailbox = link.try_lock().ok()?;
    Some(Scene {
        local: mailbox.local,
        state: mailbox.scene.clone()?,
    })
}
pub fn capabilities(value: u8) {
    if let Some(link) = active() {
        if let Ok(mut mailbox) = link.try_lock() {
            mailbox.capabilities = value & 7;
        }
    }
}
pub fn observe(id: u64, generation: u64, pose: Pose) -> bool {
    let Some(link) = active() else {
        return false;
    };
    let Ok(mut mailbox) = link.try_lock() else {
        return false;
    };
    observe_in(&mut mailbox, id, generation, pose)
}
fn observe_in(mailbox: &mut Mailbox, id: u64, generation: u64, pose: Pose) -> bool {
    if !pose.valid()
        || !mailbox.scene.as_ref().is_some_and(|scene| {
            scene.entities.iter().any(|entity| {
                entity.id == id
                    && entity.generation == generation
                    && entity.owner == Some(mailbox.local)
            })
        })
    {
        return false;
    }
    if !mailbox.samples.contains_key(&id) && mailbox.samples.len() >= MAX_VISIBLE {
        return false;
    }
    let previous = mailbox.samples.get(&id).map_or(0, |report| report.sequence);
    let Some(sequence) = previous.checked_add(1) else {
        return false;
    };
    mailbox.samples.insert(
        id,
        Report {
            id,
            generation,
            sequence,
            pose,
        },
    );
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared_world::entities::{Entity, Kind, Task};
    #[test]
    fn only_the_current_generation_owner_can_publish_title_observations() {
        let pose = Pose {
            position: [0.0; 3],
            heading: 0.0,
            velocity: [0.0; 3],
        };
        let entity = Entity {
            id: 3,
            kind: Kind::Pedestrian,
            model: 1,
            driver_model: None,
            pose,
            task: Task::Wander,
            owner: Some(9),
            generation: 4,
        };
        let mut mailbox = Mailbox {
            local: 9,
            capabilities: 1,
            scene: Some(State {
                world: "a".repeat(32),
                revision: 1,
                entities: vec![entity],
            }),
            samples: BTreeMap::new(),
            cursor: 0,
        };
        assert!(!observe_in(&mut mailbox, 3, 3, pose));
        assert!(!observe_in(&mut mailbox, 8, 4, pose));
        assert!(observe_in(&mut mailbox, 3, 4, pose));
        assert!(observe_in(&mut mailbox, 3, 4, pose));
        assert_eq!(mailbox.samples[&3].sequence, 2);
        mailbox.local = 10;
        assert!(!observe_in(&mut mailbox, 3, 4, pose));
    }
    #[test]
    fn all_visible_owned_entities_report_in_bounded_rotating_batches() {
        let pose = Pose {
            position: [0.0; 3],
            heading: 0.0,
            velocity: [0.0; 3],
        };
        let world = "a".repeat(32);
        let entities = (1..=MAX_VISIBLE as u64)
            .map(|id| Entity {
                id,
                kind: Kind::Pedestrian,
                model: 1,
                driver_model: None,
                pose,
                task: Task::Wander,
                owner: Some(9),
                generation: 4,
            })
            .collect();
        let mut mailbox = Mailbox {
            local: 9,
            capabilities: 1,
            scene: Some(State {
                world: world.clone(),
                revision: 1,
                entities,
            }),
            samples: BTreeMap::new(),
            cursor: 0,
        };
        for id in 1..=MAX_VISIBLE as u64 {
            assert!(
                observe_in(&mut mailbox, id, 4, pose),
                "entity {id} must not be starved by the first eight"
            );
        }
        let mut received = std::collections::BTreeSet::new();
        for _ in 0..MAX_VISIBLE.div_ceil(MAX_REPORTS) {
            let batch = mailbox.request(&world);
            assert!(batch.reports.len() <= MAX_REPORTS);
            for report in batch.reports {
                assert_eq!(report.sequence, 1);
                received.insert(report.id);
            }
        }
        assert_eq!(received.len(), MAX_VISIBLE);
        assert_eq!(mailbox.request(&world).reports[0].id, 1);
        let changed = mailbox.request(&"b".repeat(32));
        assert!(changed.reports.is_empty());
        assert!(mailbox.samples.is_empty());
        assert!(mailbox.scene.is_none());
    }
}
