// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread's share: the server's word read (cells, answers, appearances), the
//! proposals to send, the session ended and the routing bucket left.

use std::collections::BTreeSet;

use romevi_session::entity::EntityId;
use romevi_session::order::{ClearZone, clear_zone};
use romevi_session::packet::{Appearance, ToServer};

use super::state::{Dressing, STATE, Streets};

/// Answers kept between frames.
pub(super) const KEPT: usize = 64;

/// What the server said.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Order {
    Cells {
        on: bool,
        /// The player's routing bucket has no population.
        empty: bool,
        size: f32,
        cells: BTreeSet<(i32, i32)>,
        /// The places kept clear of the game's own pedestrians on foot, whatever `on` says.
        clear: Vec<ClearZone>,
    },
    Answer {
        accepted: Vec<(u32, EntityId)>,
        refused: Vec<(u32, u32)>,
    },
    /// How the streets' own asked about look.
    Appearance(Vec<(EntityId, Appearance)>),
}

/// The server's word on the streets, if `order` is some and every value is one the game takes.
pub(super) fn read(order: &romevi_session::Order) -> Option<Order> {
    match order {
        romevi_session::Order::Streets(streets) => {
            let size = streets.size;
            (size.is_finite() && size > 0.0).then(|| Order::Cells {
                on: streets.on,
                empty: streets.empty,
                size,
                cells: streets.cells.iter().copied().collect(),
                clear: clear_zone::checked(&streets.clear),
            })
        }
        romevi_session::Order::StreetAnswer(answer) => Some(Order::Answer {
            accepted: answer
                .accepted
                .iter()
                .filter_map(|&(reference, entity)| {
                    Some((reference, EntityId::new(u64::from(entity))?))
                })
                .collect(),
            refused: answer.refused.clone(),
        }),
        romevi_session::Order::Appearances(appearances) => Some(Order::Appearance(
            appearances
                .looks
                .iter()
                .filter_map(|&(entity, outfit, dirt)| {
                    let id = EntityId::new(u64::from(entity))?;
                    Some((
                        id,
                        Appearance {
                            outfit,
                            dirt,
                            plate: None,
                        }
                        .checked(),
                    ))
                })
                .collect(),
        )),
        _ => None,
    }
}

/// The session thread's share: the server's word.
pub(crate) fn orders(received: &[romevi_session::Order]) {
    let Ok(mut streets) = STATE.lock() else {
        return;
    };
    for order in received.iter().filter_map(read) {
        if streets.orders.len() == KEPT {
            streets.orders.pop_front();
        }
        streets.orders.push_back(order);
    }
}

/// For the session thread: the proposals to send.
pub(crate) fn requests() -> Vec<ToServer> {
    STATE
        .lock()
        .map(|mut streets| std::mem::take(&mut streets.outgoing))
        .unwrap_or_default()
}

/// The session ended: the streets are this game's own again.
pub(crate) fn clear() {
    if let Ok(mut streets) = STATE.lock() {
        streets.orders.clear();
        streets.outgoing.clear();
        streets.reset = true;
    }
}

/// The player is in another routing bucket now: what this game kept of the old bucket's streets
/// is forgotten (its own population is proposed in the new one).
pub(crate) fn moved() {
    if let Ok(mut streets) = STATE.lock() {
        forget_bucket(&mut streets);
    }
}

pub(super) fn forget_bucket(streets: &mut Streets) {
    streets.dressing = Dressing::default();
    streets.own.clear();
    streets.driving.clear();
    streets.pace = Default::default();
    streets.cyclists = Default::default();
    streets.dealt.clear();
    streets.seen.clear();
}
