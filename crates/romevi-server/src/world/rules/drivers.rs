// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds told to drive (`Task::Drive`, `Task::DriveTo`): the drive ends once the ped no longer
//! holds the driver's seat of its vehicle, is dead, or the vehicle is a wreck or gone. Its
//! simulating game ends a drive to a place when it arrives.
use romevi_session::DRIVER;
use romevi_session::entity::{EntityId, Kind, Task, ped_flag};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::holder;

impl<L> World<L> {
    /// Every drive that can no longer go on ends: resources hear `romevi:pedTaskEnded` once
    /// for each.
    pub(crate) fn keep_drivers(&mut self) -> Decisions {
        let over: Vec<EntityId> = self
            .entities
            .all()
            .filter(|entity| entity.kind == Kind::Ped)
            .filter_map(|entity| {
                let ped = entity.ped()?;
                let (Task::Drive { vehicle, .. } | Task::DriveTo { vehicle, .. }) = &ped.task
                else {
                    return None;
                };
                let running = ped.flags & ped_flag::TASK_ENDED == 0;
                (running && !self.drives_on(entity.id, *vehicle, entity.dead()))
                    .then_some(entity.id)
            })
            .collect();
        let mut decisions = Decisions::default();
        for id in over {
            decisions.resources.extend(self.end_task(id));
        }
        decisions
    }

    /// Whether ped `id` (`dead` or not) can go on driving `vehicle`: alive, at its wheel, and the
    /// vehicle there and no wreck.
    fn drives_on(&self, id: EntityId, vehicle: EntityId, dead: bool) -> bool {
        let at_wheel = self.entities.seat_of(holder(id)) == Some((vehicle, DRIVER));
        let car_runs = self.entities.get(vehicle).is_some_and(|car| !car.dead());
        !dead && at_wheel && car_runs
    }
}
