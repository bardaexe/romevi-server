// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How often a game is passed each other player's body pose: by how near the player is and how
//! many are nearer. The nearest few, close by, every round (each of the game's syncs); more of
//! them, a little farther, every other round; more again, farther still, every third round; the
//! rest never: a body that far is too small to see its limbs. A player's round is spread by their
//! number, so the players of one tier do not all come in the same round.

use romevi_session::PlayerId;

/// One tier: how many players it takes, how near they must be, and every how many rounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tier {
    /// The most players in the tier.
    pub(crate) players: usize,
    /// The farthest a player of the tier may be, in metres.
    pub(crate) within: u32,
    /// The tier's players are passed on every this many rounds.
    pub(crate) every: u64,
}

/// The tiers, nearest first: a player goes into the first one with room that they are near
/// enough for.
pub(crate) const TIERS: [Tier; 3] = [
    Tier {
        players: 4,
        within: 40,
        every: 1,
    },
    Tier {
        players: 10,
        within: 60,
        every: 2,
    },
    Tier {
        players: 20,
        within: 150,
        every: 3,
    },
];

/// Of the other players (each with how far they are from the viewer, in metres), those whose
/// pose is due in the viewer's round `round`, nearest first.
pub(crate) fn due(round: u64, others: &[(PlayerId, f32)]) -> Vec<PlayerId> {
    let mut ranked: Vec<(PlayerId, f32)> = others
        .iter()
        .copied()
        .filter(|(_, distance)| distance.is_finite())
        .collect();
    ranked.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    let mut taken = [0usize; TIERS.len()];
    let mut due = Vec::new();
    for (player, distance) in ranked {
        let Some(tier) = (0..TIERS.len()).find(|&tier| {
            taken[tier] < TIERS[tier].players && distance <= TIERS[tier].within as f32
        }) else {
            continue;
        };
        taken[tier] += 1;
        let every = TIERS[tier].every;
        if (round + player.get()).is_multiple_of(every) {
            due.push(player);
        }
    }
    due
}
