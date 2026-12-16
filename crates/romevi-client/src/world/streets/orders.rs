// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The session thread's share: the server's word read (cells, answers, appearances), the
//! proposals to send, the session ended and the routing bucket left.

use std::collections::BTreeSet;

use romevi_session::entity::EntityId;
use romevi_session::packet::{Appearance, ToServer};
use romevi_session::resource::Event;
use serde_json::Value;

use super::state::{Dressing, STATE, Streets};

pub(super) const STREETS: &str = "romevi:streets";

pub(super) const ANSWER: &str = "romevi:street";

pub(super) const APPEARANCE: &str = "romevi:appearance";

/// Answers kept between frames.
pub(super) const KEPT: usize = 64;

/// What the server said.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Order {
    Cells {
        on: bool,
        /// The player's routing bucket has no population (absent from an older server: false).
        empty: bool,
        size: f32,
        cells: BTreeSet<(i32, i32)>,
    },
    Answer {
        accepted: Vec<(u32, EntityId)>,
        refused: Vec<(u32, u32)>,
    },
    /// How the streets' own asked about look.
    Appearance(Vec<(EntityId, Appearance)>),
}

pub(super) fn read(event: &Event) -> Option<Order> {
    let body = event.args.first()?;
    let pairs = |key: &str| -> Vec<(u64, i64)> {
        body.get(key)
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|pair| Some((pair.get(0)?.as_u64()?, pair.get(1)?.as_i64()?)))
                    .collect()
            })
            .unwrap_or_default()
    };
    match event.name.as_str() {
        STREETS => {
            let size = body.get("size")?.as_f64()? as f32;
            let cells = body
                .get("cells")?
                .as_array()?
                .iter()
                .filter_map(|cell| {
                    Some((
                        i32::try_from(cell.get(0)?.as_i64()?).ok()?,
                        i32::try_from(cell.get(1)?.as_i64()?).ok()?,
                    ))
                })
                .collect();
            let on = body.get("on")?.as_bool()?;
            let empty = body.get("empty").and_then(Value::as_bool).unwrap_or(false);
            (size.is_finite() && size > 0.0).then_some(Order::Cells {
                on,
                empty,
                size,
                cells,
            })
        }
        ANSWER => {
            let accepted = body
                .get("accepted")?
                .as_array()?
                .iter()
                .filter_map(|pair| {
                    Some((
                        u32::try_from(pair.get(0)?.as_u64()?).ok()?,
                        EntityId::new(pair.get(1)?.as_u64()?)?,
                    ))
                })
                .collect();
            let refused = pairs("refused")
                .into_iter()
                .filter_map(|(reference, code)| {
                    Some((u32::try_from(reference).ok()?, u32::try_from(code).ok()?))
                })
                .collect();
            Some(Order::Answer { accepted, refused })
        }
        APPEARANCE => Some(Order::Appearance(
            body.get("looks")?
                .as_array()?
                .iter()
                .filter_map(|look| {
                    let id = EntityId::new(look.get(0)?.as_u64()?)?;
                    let outfit = u32::try_from(look.get(1)?.as_u64()?).ok()?;
                    let dirt = look.get(2)?.as_f64().map(|dirt| dirt as f32);
                    Some((id, Appearance { outfit, dirt }.checked()))
                })
                .collect(),
        )),
        _ => None,
    }
}

/// The session thread's share: the server's word.
pub(crate) fn orders(events: &[Event]) {
    let Ok(mut streets) = STATE.lock() else {
        return;
    };
    for order in events.iter().filter_map(read) {
        if streets.orders.len() == KEPT {
            streets.orders.pop_front();
        }
        streets.orders.push_back(order);
    }
}

/// Whether the server said the player's routing bucket has no population: the game spawns
/// none (`crate::world::spawn` holds every density at 0).
pub(crate) fn empty() -> bool {
    STATE.lock().is_ok_and(|streets| streets.empty)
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
    streets.dealt.clear();
    streets.seen.clear();
}
