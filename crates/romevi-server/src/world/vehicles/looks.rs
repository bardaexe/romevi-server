// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The looks resources gave shared vehicles (`vehicle:SetParts`): kept while the vehicle lives,
//! told to every game when one changes or goes ([`Order::VehicleLooks`]), and all of them to a
//! game whose push stream opens. Each game fits a look on its own copy of the vehicle.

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

    /// Every look, for a game whose push stream opened: as few orders as fit.
    pub(crate) fn everyone(&self) -> Vec<Order> {
        let all: Vec<(u32, u32, Vec<u32>)> = self
            .looks
            .iter()
            .map(|(id, look)| (id.get(), look.preset, look.parts.clone()))
            .collect();
        all.chunks(LOOKS_PER_ORDER)
            .map(|chunk| order(chunk.to_vec()))
            .collect()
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
        assert_eq!(looks.everyone().len(), 1);
        assert_eq!(sent(looks.clear(van)), [(van.get(), 0, vec![])]);
        assert!(looks.clear(van).is_none());
        assert!(looks.forget_gone(|_| true).is_none());
        assert_eq!(
            sent(looks.forget_gone(|id| id != car)),
            [(car.get(), 0, vec![])]
        );
        assert!(looks.everyone().is_empty());
    }

    #[test]
    fn many_looks_go_in_orders_that_fit_a_packet() {
        let mut looks = Looks::default();
        let full: Vec<u32> = (1..=romevi_session::vehicle_look::MAX_VEHICLE_LOOK_PARTS as u32)
            .map(|part| part | 0x8000_0000)
            .collect();
        for n in 0..(LOOKS_PER_ORDER as u64 * 2 + 1) {
            looks.set(vehicle(n), VehicleLook::new(u32::MAX, full.clone()));
        }
        let orders = looks.everyone();
        assert_eq!(orders.len(), 3);
        for order in orders {
            let bytes = romevi_session::packet::ToClient::Order(order)
                .encode()
                .unwrap();
            assert!(bytes.len() <= romevi_session::packet::MAX_PACKET);
        }
    }
}
