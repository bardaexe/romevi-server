// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The looks resources gave shared peds (`ped:SetSkin`): kept while the ped lives, told to every
//! game when one changes or goes ([`Order::PedLooks`]), and all of them to a game whose push
//! stream opens. Each game dresses its own copy of the ped in it.

use std::collections::BTreeMap;

use romevi_session::entity::EntityId;
use romevi_session::order::PedLooks;
use romevi_session::{Look, Order};

/// The most looks one order carries: a full look (64 pieces and their colours) is under 2 KB of
/// text, so an order stays under a packet's limit.
pub(crate) const LOOKS_PER_ORDER: usize = 32;

/// Every shared ped's look a resource gave.
#[derive(Debug, Default)]
pub(crate) struct Looks {
    looks: BTreeMap<EntityId, Look>,
}

/// The order for `looks`: each `(ped, look)`, none for a ped that has none any more.
fn order(looks: &[(EntityId, Option<&Look>)]) -> Order {
    let mut told = PedLooks {
        looks: Vec::with_capacity(looks.len()),
        variants: Vec::new(),
        heights: Vec::new(),
    };
    for (id, look) in looks {
        match look {
            Some(look) => {
                told.looks.push((id.get(), look.model, look.pieces.clone()));
                if !look.variants.is_empty() {
                    told.variants.push((id.get(), look.variants.clone()));
                }
                if look.height != 0 {
                    told.heights.push((id.get(), look.height));
                }
            }
            None => told.looks.push((id.get(), 0, Vec::new())),
        }
    }
    Order::PedLooks(told)
}

impl Looks {
    pub(crate) fn get(&self, id: EntityId) -> Option<&Look> {
        self.looks.get(&id)
    }

    /// Ped `id` is drawn as `look` now: what every game is told. None when it already was.
    pub(crate) fn set(&mut self, id: EntityId, look: Look) -> Option<Order> {
        if self.looks.get(&id) == Some(&look) {
            return None;
        }
        let told = order(&[(id, Some(&look))]);
        self.looks.insert(id, look);
        Some(told)
    }

    /// Ped `id` has no look of a resource's any more: what every game is told, none when it had
    /// none. Each game makes its copy again in its model's own look.
    pub(crate) fn clear(&mut self, id: EntityId) -> Option<Order> {
        self.looks.remove(&id).map(|_| order(&[(id, None)]))
    }

    /// The peds that are gone, forgotten: what every game is told, none when none went.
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
        let told: Vec<(EntityId, Option<&Look>)> = gone.iter().map(|id| (*id, None)).collect();
        Some(order(&told))
    }

    /// Every look, for a game whose push stream opened: as few orders as fit.
    pub(crate) fn everyone(&self) -> Vec<Order> {
        let all: Vec<(EntityId, Option<&Look>)> = self
            .looks
            .iter()
            .map(|(id, look)| (*id, Some(look)))
            .collect();
        all.chunks(LOOKS_PER_ORDER).map(order).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::MAX_LOOK_PIECES;
    use romevi_session::entity::ENTITY_BASE;

    fn ped(n: u64) -> EntityId {
        EntityId::new(u64::from(ENTITY_BASE) + n).unwrap()
    }

    fn sent(order: Option<Order>) -> PedLooks {
        match order {
            Some(Order::PedLooks(told)) => told,
            other => panic!("not a ped look order: {other:?}"),
        }
    }

    #[test]
    fn a_look_is_told_once_cleared_and_forgotten_with_its_ped() {
        let mut looks = Looks::default();
        let (guard, clerk) = (ped(1), ped(2));
        let uniform =
            Look::with_variants(0x705E_61F2, vec![11, 12], vec![(12, 3)]).with_height(187);
        let told = sent(looks.set(guard, uniform.clone()));
        assert_eq!(told.looks, [(guard.get(), 0x705E_61F2, vec![11, 12])]);
        assert_eq!(told.variants, [(guard.get(), vec![(12, 3)])]);
        assert_eq!(told.heights, [(guard.get(), 187)]);
        assert!(looks.set(guard, uniform.clone()).is_none(), "the same look");
        assert_eq!(looks.get(guard), Some(&uniform));
        looks.set(clerk, Look::new(0x705E_61F2, vec![5]));
        assert_eq!(looks.everyone().len(), 1);
        assert_eq!(sent(looks.clear(clerk)).looks, [(clerk.get(), 0, vec![])]);
        assert!(looks.clear(clerk).is_none());
        assert!(looks.forget_gone(|_| true).is_none());
        let gone = sent(looks.forget_gone(|id| id != guard));
        assert_eq!(gone.looks, [(guard.get(), 0, vec![])]);
        assert!(gone.variants.is_empty() && gone.heights.is_empty());
        assert!(looks.everyone().is_empty());
    }

    #[test]
    fn many_looks_go_in_orders_that_fit_a_packet() {
        let mut looks = Looks::default();
        let pieces: Vec<u32> = (1..=MAX_LOOK_PIECES as u32)
            .map(|piece| piece | 0x8000_0000)
            .collect();
        let colours: Vec<(u32, u32)> = pieces.iter().map(|piece| (*piece, u32::MAX)).collect();
        let full = Look::with_variants(u64::MAX, pieces, colours).with_height(192);
        for n in 0..(LOOKS_PER_ORDER as u64 * 2 + 1) {
            looks.set(ped(n), full.clone());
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
