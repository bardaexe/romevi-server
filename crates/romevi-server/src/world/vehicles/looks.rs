// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The looks resources gave shared vehicles (`vehicle:SetParts`): kept while the vehicle lives,
//! told to the games that show the vehicle when one changes or goes ([`Order::VehicleLooks`]),
//! and to a game when the vehicle comes into its view (`crate::world::views::Scope`). Each game
//! fits a look on its own copy of the vehicle.
//!
//! Games that fit everything a vehicle has are told `super::parts` instead.

use std::collections::BTreeMap;

use romevi_session::entity::EntityId;
use romevi_session::order::VehicleLooks;
use romevi_session::{Order, VehicleLook};

/// The most looks one order carries: a full look is under 3 KB of text, so an order stays under a
/// packet's limit.
pub(crate) const LOOKS_PER_ORDER: usize = 64;

/// Every shared vehicle's look a resource gave.
#[derive(Debug, Default)]
pub(crate) struct Looks {
    looks: BTreeMap<EntityId, VehicleLook>,
}

fn order(looks: Vec<(u32, u32, Vec<u32>)>) -> Order {
    Order::VehicleLooks(VehicleLooks { looks })
}

impl Looks {
    pub(crate) fn get(&self, id: EntityId) -> Option<&VehicleLook> {
        self.looks.get(&id)
    }

    /// Vehicle `id` looks like `look` now: what every game is told. None when it already did.
    pub(crate) fn set(&mut self, id: EntityId, look: VehicleLook) -> Option<Order> {
        if self.looks.get(&id) == Some(&look) {
            return None;
        }
        let told = order(vec![(id.get(), look.preset, look.parts.clone())]);
        self.looks.insert(id, look);
        Some(told)
    }

    /// Vehicle `id` has no look of a resource's any more: what every game is told, none when it
    /// had none. A game keeps what it fitted (parts are never taken off a car); its next copy of
    /// the vehicle is the model's own.
    pub(crate) fn clear(&mut self, id: EntityId) -> Option<Order> {
        self.looks
            .remove(&id)
            .map(|_| order(vec![(id.get(), 0, Vec::new())]))
    }

    /// A player replaced or took off these parts of vehicle `id` in the game: no resource's any more.
    /// No game is told: one that hears only of looks would take the parts off and show nothing instead.
    pub(crate) fn forget_parts(&mut self, id: EntityId, gone: &[u32]) {
        if let Some(look) = self.looks.get_mut(&id) {
            look.parts.retain(|part| !gone.contains(part));
            if look.preset == 0 && look.parts.is_empty() {
                self.looks.remove(&id);
            }
        }
    }

    /// The vehicles that are gone, forgotten: what every game is told, none when none went.
    pub(crate) fn forget_gone(&mut self, alive: impl Fn(EntityId) -> bool) -> Option<Order> {
        let gone: Vec<EntityId> = self
            .looks
            .keys()
            .filter(|id| !alive(**id))
            .copied()
            .collect();
        if gone.is_empty() {
            return None;
        }
        for id in &gone {
            self.looks.remove(id);
        }
        Some(order(
            gone.iter().map(|id| (id.get(), 0, Vec::new())).collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::entity::ENTITY_BASE;

    fn vehicle(n: u64) -> EntityId {
        EntityId::new(u64::from(ENTITY_BASE) + n).unwrap()
    }

    fn sent(order: Option<Order>) -> Vec<(u32, u32, Vec<u32>)> {
        match order {
            Some(Order::VehicleLooks(told)) => told.looks,
            other => panic!("not a vehicle look order: {other:?}"),
        }
    }

    #[test]
    fn a_look_is_told_once_cleared_and_forgotten_with_its_vehicle() {
        let mut looks = Looks::default();
        let (car, van) = (vehicle(1), vehicle(2));
        let police = VehicleLook::new(7, vec![11, 12]);
        assert_eq!(
            sent(looks.set(car, police.clone())),
            [(car.get(), 7, vec![11, 12])]
        );
        assert!(
            looks.set(car, police.clone()).is_none(),
            "the same look again"
        );
        assert_eq!(looks.get(car), Some(&police));
        looks.set(van, VehicleLook::new(0, vec![5]));
        assert_eq!(sent(looks.clear(van)), [(van.get(), 0, vec![])]);
        assert!(looks.clear(van).is_none());
        assert!(looks.forget_gone(|_| true).is_none());
        assert_eq!(
            sent(looks.forget_gone(|id| id != car)),
            [(car.get(), 0, vec![])]
        );
        assert_eq!(looks.get(car), None);
    }
}
