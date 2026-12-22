// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The voice effects the server defined (the order `voiceEffects`), handed to the voice engine:
//! each frame of speech then names the one it is heard through.

use romevi_session::Order;
use romevi_voice::effects::Table;

use super::VOICE;

/// The orders of one synchronisation (the session thread): the last table among them is the
/// table now.
pub(crate) fn receive(orders: &[Order]) {
    if let Some(table) = newest(orders) {
        tracing::info!("voice: the server has {} voice effects", table.count());
        VOICE.set_effects(table);
    }
}

fn newest(orders: &[Order]) -> Option<Table> {
    orders.iter().rev().find_map(|order| match order {
        Order::VoiceEffects(sent) => Some(Table::new(sent)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::voice_effect::{VoiceEffect, VoiceEffects};

    #[test]
    fn the_last_table_of_a_turn_counts() {
        let order = |ids: &[u8]| {
            Order::VoiceEffects(VoiceEffects {
                effects: ids.iter().map(|id| VoiceEffect::neutral(*id)).collect(),
            })
        };
        assert_eq!(newest(&[]), None);
        let table = newest(&[order(&[1, 2]), order(&[3])]).unwrap();
        assert_eq!((table.count(), table.get(3).is_some()), (1, true));
        // An empty one takes the effects away.
        assert_eq!(newest(&[order(&[1]), order(&[])]), Some(Table::default()));
    }
}
