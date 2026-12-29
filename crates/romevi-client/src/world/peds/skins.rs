// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared peds' skins (`Order::PedLooks`, protocol 28): the server's orders read into a table by
//! ped. Each copy is dressed in its ped's skin (`super::anew`) the way other players' stand-ins are
//! (`crate::world::look::worn`).

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_session::{Look, Order};

/// Each shared ped's skin, by its entity id: model, pieces and their colours.
static SKINS: Mutex<BTreeMap<u32, Look>> = Mutex::new(BTreeMap::new());

fn skins() -> std::sync::MutexGuard<'static, BTreeMap<u32, Look>> {
    SKINS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `received`'s ped skins into `table`: an entry with model 0, or with no pieces and no height,
/// removes its ped's.
pub(super) fn read(table: &mut BTreeMap<u32, Look>, received: &[Order]) {
    for order in received {
        let Order::PedLooks(told) = order else {
            continue;
        };
        for (ped, model, pieces) in &told.looks {
            let variants = told
                .variants
                .iter()
                .find(|(of, _)| of == ped)
                .map(|(_, variants)| variants.clone())
                .unwrap_or_default();
            let height = told
                .heights
                .iter()
                .find(|(of, _)| of == ped)
                .map_or(0, |(_, height)| *height);
            let skin = Look::with_variants(*model, pieces.clone(), variants).with_height(height);
            if skin.model == 0 || skin.is_plain() {
                table.remove(ped);
            } else {
                table.insert(*ped, skin);
            }
        }
    }
}

/// From the session thread: the server's orders of one synchronisation.
pub(crate) fn orders(received: &[Order]) {
    read(&mut skins(), received);
}

/// The session ended: the skins are sent again by the next server.
pub(crate) fn clear() {
    skins().clear();
}

/// Shared ped `id`'s skin, if a resource gave it one.
pub(super) fn of(id: u32) -> Option<Look> {
    skins().get(&id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::order::PedLooks;

    #[test]
    fn the_orders_set_replace_and_take_away_each_ped_s_skin() {
        let mut table = BTreeMap::new();
        let told = |looks, variants| {
            Order::PedLooks(PedLooks {
                looks,
                variants,
                heights: vec![(8, 162)],
            })
        };
        read(
            &mut table,
            &[told(
                vec![(7, 0x1234, vec![1, 2]), (8, 0x1234, vec![3])],
                vec![(7, vec![(2, 9)])],
            )],
        );
        assert_eq!(
            table[&7],
            Look::with_variants(0x1234, vec![1, 2], vec![(2, 9)])
        );
        assert_eq!(table[&8], Look::new(0x1234, vec![3]).with_height(162));
        read(&mut table, &[told(vec![(8, 0, vec![])], vec![])]);
        assert!(!table.contains_key(&8));
        read(&mut table, &[told(vec![(7, 0x1234, vec![4])], vec![])]);
        assert_eq!(table[&7], Look::new(0x1234, vec![4]));
    }
}
