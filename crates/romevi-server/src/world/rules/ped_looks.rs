// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared peds' looks (`ped:SetSkin`, `ped:ClearSkin`): checked, kept in `World::ped_looks` and
//! told to every game.

use romevi_session::Look;
use romevi_session::entity::{EntityId, Kind};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;

impl<L> World<L> {
    /// `ped:SetSkin`: ped `id` is drawn as `look` (checked; its model must be the ped's own);
    /// every game is told.
    pub(crate) fn set_ped_look(&mut self, id: EntityId, look: Look) -> Result<Decisions, Refusal> {
        let model = self.ped_model(id)?;
        look.check().map_err(|_| Refusal::State)?;
        if look.model != model {
            return Err(Refusal::State);
        }
        let mut decisions = Decisions::default();
        decisions.everyone.extend(self.ped_looks.set(id, look));
        Ok(decisions)
    }

    /// `ped:ClearSkin`: ped `id` has no look of a resource's; every game is told.
    pub(crate) fn clear_ped_look(&mut self, id: EntityId) -> Result<Decisions, Refusal> {
        self.ped_model(id)?;
        let mut decisions = Decisions::default();
        decisions.everyone.extend(self.ped_looks.clear(id));
        Ok(decisions)
    }

    /// Shared ped `id`'s model, or why not.
    fn ped_model(&self, id: EntityId) -> Result<u64, Refusal> {
        match self.entities.get(id) {
            Some(entity) if entity.kind == Kind::Ped => Ok(entity.model),
            _ => Err(Refusal::Unknown),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::rules::peds::ResourceLimits;
    use romevi_session::Order;
    use romevi_session::entity::Body;

    /// A model no game would make, for the test's ped.
    const MODEL: u64 = 0x0123_4567_89AB_CDEF;
    /// What a resource may make.
    const LIMITS: ResourceLimits = ResourceLimits {
        entities: 10,
        peds: 10,
    };

    fn told(decisions: &Decisions) -> Vec<(u32, u64, Vec<u32>)> {
        match decisions.everyone.as_slice() {
            [Order::PedLooks(told)] => told.looks.clone(),
            other => panic!("not one ped look order: {other:?}"),
        }
    }

    #[test]
    fn a_ped_s_skin_of_its_own_model_is_kept_told_and_taken_back() {
        let mut world: World<()> = World::new();
        let (ped, _) = world
            .create_ped("guards", MODEL, ([0.0; 3], 0.0), LIMITS)
            .unwrap();
        let skin = Look::new(MODEL, vec![11, 12]);
        let set = world.set_ped_look(ped, skin.clone()).unwrap();
        assert_eq!(told(&set), [(ped.get(), MODEL, vec![11, 12])]);
        assert_eq!(world.ped_looks.get(ped), Some(&skin));
        // The same skin again tells nobody.
        assert!(world.set_ped_look(ped, skin).unwrap().everyone.is_empty());
        let cleared = world.clear_ped_look(ped).unwrap();
        assert_eq!(told(&cleared), [(ped.get(), 0, vec![])]);
        assert!(world.ped_looks.get(ped).is_none());
    }

    #[test]
    fn a_skin_of_another_model_or_no_skin_or_no_ped_is_refused() {
        let mut world: World<()> = World::new();
        let (ped, _) = world
            .create_ped("guards", MODEL, ([0.0; 3], 0.0), LIMITS)
            .unwrap();
        let other = Look::new(MODEL + 1, vec![11]);
        assert!(matches!(
            world.set_ped_look(ped, other),
            Err(Refusal::State)
        ));
        let twice = Look::new(MODEL, vec![11, 11]);
        assert!(matches!(
            world.set_ped_look(ped, twice),
            Err(Refusal::State)
        ));
        let (car, _) = world
            .create_vehicle("guards", MODEL, &Body::at([0.0; 3], 0.0), LIMITS)
            .unwrap();
        assert!(matches!(
            world.set_ped_look(car, Look::new(MODEL, vec![11])),
            Err(Refusal::Unknown)
        ));
        assert!(world.ped_looks.get(ped).is_none());
    }
}
