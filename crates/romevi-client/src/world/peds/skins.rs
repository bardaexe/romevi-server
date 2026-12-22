// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared peds' skins (`Order::PedLooks`, protocol 28): the server's orders read into a table by
//! ped, and each copy dressed in its ped's skin once it is made, made again or made with another
//! model, and whenever its skin changes. A copy dressed in a skin that was taken away is made
//! again, in its model's own look. Dressed the way other players' stand-ins are.

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_game::outfit::Source;
use romevi_session::{Look, Order};

use crate::game::{dress, every_style, height};

/// Each shared ped's skin, by its entity id: model, pieces and their colours.
static SKINS: Mutex<BTreeMap<u32, Look>> = Mutex::new(BTreeMap::new());

fn skins() -> std::sync::MutexGuard<'static, BTreeMap<u32, Look>> {
    SKINS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What a copy is dressed in: its ped and the skin.
pub(super) type Worn = Option<(u128, Look)>;

/// What a live copy does about its ped's skin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Dressing {
    /// Nothing to do.
    Keep,
    /// Dress it in this skin.
    Dress(Look),
    /// Only its height changed: it is dressed already.
    Resize(Look),
    /// Its skin was taken away, or its skin's height: make it again.
    Remake,
}

/// For a copy `ped` of `model` dressed in `worn`, when its ped's skin is `skin`.
pub(super) fn dressing(ped: u128, model: u64, worn: &Worn, skin: Option<&Look>) -> Dressing {
    match (skin, worn) {
        // A skin of another model is never put on (the server keeps it to the ped's own).
        (Some(wanted), _) if wanted.model != model => Dressing::Keep,
        (Some(wanted), Some((dressed, on))) if *dressed == ped && on == wanted => Dressing::Keep,
        (Some(wanted), Some((dressed, on))) if *dressed == ped => {
            if on.height != 0 && wanted.height == 0 {
                Dressing::Remake
            } else if on.clone().with_height(wanted.height) == *wanted {
                Dressing::Resize(wanted.clone())
            } else {
                Dressing::Dress(wanted.clone())
            }
        }
        (Some(wanted), _) => Dressing::Dress(wanted.clone()),
        (None, Some((dressed, _))) if *dressed == ped => Dressing::Remake,
        (None, _) => Dressing::Keep,
    }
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

/// Dress live copy `ped` (of `model`) of shared ped `id` when its skin asks for it; whether it
/// is to be made again instead.
pub(super) fn dress_copy(id: u32, ped: u128, model: u64, worn: &mut Worn) -> bool {
    let skin = skins().get(&id).cloned();
    match dressing(ped, model, worn, skin.as_ref()) {
        Dressing::Keep => false,
        Dressing::Dress(skin) => {
            tracing::info!(
                "skin: shared ped {id}: dressing it in its skin ({} pieces)",
                skin.pieces.len()
            );
            // A skin with a height only: the model's own clothes stay on.
            if !skin.pieces.is_empty() {
                every_style::dress(ped, model, &skin.pieces, Source::Other);
                dress::colour(ped, &skin.variants);
            }
            height::give(ped, skin.height);
            *worn = Some((ped, skin));
            false
        }
        Dressing::Resize(skin) => {
            height::give(ped, skin.height);
            *worn = Some((ped, skin));
            false
        }
        Dressing::Remake => {
            tracing::info!(
                "skin: shared ped {id}: its skin or its height was taken away; making it again"
            );
            every_style::forget(ped);
            *worn = None;
            true
        }
    }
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

    #[test]
    fn a_copy_is_dressed_once_dressed_again_when_remade_and_remade_when_its_skin_goes() {
        let skin = Look::new(0x1234, vec![1, 2]);
        assert_eq!(
            dressing(5, 0x1234, &None, Some(&skin)),
            Dressing::Dress(skin.clone())
        );
        let worn = Some((5, skin.clone()));
        assert_eq!(dressing(5, 0x1234, &worn, Some(&skin)), Dressing::Keep);
        // The copy was made again (another ped): dressed again.
        assert_eq!(
            dressing(6, 0x1234, &worn, Some(&skin)),
            Dressing::Dress(skin.clone())
        );
        let other = Look::new(0x1234, vec![3]);
        assert_eq!(
            dressing(5, 0x1234, &worn, Some(&other)),
            Dressing::Dress(other)
        );
        // Another height alone does not dress it again; a height taken away makes it again.
        let tall = skin.clone().with_height(187);
        assert_eq!(
            dressing(5, 0x1234, &worn, Some(&tall)),
            Dressing::Resize(tall.clone())
        );
        let worn_tall = Some((5, tall));
        assert_eq!(
            dressing(5, 0x1234, &worn_tall, Some(&skin)),
            Dressing::Remake
        );
        assert_eq!(dressing(5, 0x1234, &worn, None), Dressing::Remake);
        assert_eq!(dressing(5, 0x1234, &None, None), Dressing::Keep);
        assert_eq!(dressing(5, 0x9999, &None, Some(&skin)), Dressing::Keep);
    }
}
