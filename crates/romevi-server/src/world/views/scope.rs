// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game is told of the looks of what it shows, and only of that: the players' looks
//! (`Order::Looks`), their weapon attachments (`Order::WeaponAttachments`) and the shared
//! vehicles' looks (`Order::VehicleLooks`).
//!
//! Each game's [`Given`] is what its last view showed. A look that changes is told only to the
//! games that show its subject; one that comes into a game's view is told then, as it is now. A
//! push stream that opens starts with nothing given, so its game is told the looks of
//! everything it is shown as its first view comes. A game keeps the looks it was told by id: a
//! vehicle that lost its look while out of view is told it has none when it comes back.
use std::collections::{BTreeMap, BTreeSet};

use romevi_session::entity::EntityId;
use romevi_session::order::{Looks, VehicleLooks, WeaponAttachments};
use romevi_session::{Order, PlayerId};

/// What each game was shown at its last view, and the vehicles it was told a look of.
#[derive(Debug, Default)]
pub(crate) struct Scope {
    games: BTreeMap<PlayerId, Given>,
}

/// One game's part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Given {
    pub(crate) players: BTreeSet<PlayerId>,
    pub(crate) entities: BTreeSet<EntityId>,
    /// The vehicles this game was told a look of that it may still keep.
    looked: BTreeSet<EntityId>,
}

/// The vehicles that came into a game's view: those with a look of a resource's, and those the
/// game was told one of before.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Entered {
    pub(crate) entities: Vec<EntityId>,
}

impl Scope {
    /// `viewer`'s view shows `players` and `entities` now: the entities that came into it.
    pub(crate) fn shows(
        &mut self,
        viewer: PlayerId,
        players: BTreeSet<PlayerId>,
        entities: BTreeSet<EntityId>,
    ) -> Entered {
        let given = self.games.entry(viewer).or_default();
        let entered = entities.difference(&given.entities).copied().collect();
        given.players = players;
        given.entities = entities;
        Entered { entities: entered }
    }

    /// `viewer`'s push stream opened or closed: nothing is given to it any more.
    pub(crate) fn forget(&mut self, viewer: PlayerId) {
        self.games.remove(&viewer);
    }

    /// The players `viewer`'s game is shown; none before its first view.
    pub(crate) fn players(&self, viewer: PlayerId) -> BTreeSet<PlayerId> {
        self.games
            .get(&viewer)
            .map(|given| given.players.clone())
            .unwrap_or_default()
    }

    /// What `viewer`'s game is told of the vehicles that `entered` its view, `look` giving each
    /// one's look (preset and parts): those with one, and a bare entry for each that has none
    /// but whose look the game was told before; at most `per_order` in an order.
    pub(crate) fn entered_looks(
        &mut self,
        viewer: PlayerId,
        entered: &Entered,
        (look, per_order): (impl Fn(EntityId) -> Option<(u32, Vec<u32>)>, usize),
    ) -> Vec<Order> {
        let Some(given) = self.games.get_mut(&viewer) else {
            return Vec::new();
        };
        let mut looks = Vec::new();
        for id in &entered.entities {
            match look(*id) {
                Some((preset, parts)) => looks.push((id.get(), preset, parts)),
                None if given.looked.contains(id) => looks.push((id.get(), 0, Vec::new())),
                None => continue,
            }
        }
        given.told(&looks);
        looks
            .chunks(per_order.max(1))
            .map(|chunk| {
                Order::VehicleLooks(VehicleLooks {
                    looks: chunk.to_vec(),
                })
            })
            .collect()
    }

    /// `order` as `viewer`'s game is told it: of the looks it carries, those of what the game
    /// shows (and the game's own player's); none when none is left. Other orders pass whole.
    pub(crate) fn scoped(&mut self, viewer: PlayerId, order: Order) -> Option<Order> {
        let Order::VehicleLooks(told) = order else {
            let players = self.players(viewer);
            return cut_players(order, viewer, &players);
        };
        let given = self.games.get_mut(&viewer)?;
        let looks: Vec<_> = told
            .looks
            .into_iter()
            .filter(|(id, ..)| shown_entity(given, *id))
            .collect();
        given.told(&looks);
        (!looks.is_empty()).then_some(Order::VehicleLooks(VehicleLooks { looks }))
    }
}

/// `order` as `viewer`'s game is told it when it shows `players`: the players' looks and weapon
/// attachments of those (and of the game's own player) only; none when none is left. Every
/// other order passes whole.
pub(crate) fn cut_players(
    order: Order,
    viewer: PlayerId,
    players: &BTreeSet<PlayerId>,
) -> Option<Order> {
    let shows = |player: u64| player == viewer.get() || players.contains(&PlayerId::new(player));
    match order {
        Order::Looks(looks) => players_looks(looks, shows),
        Order::WeaponAttachments(attachments) => {
            let players: Vec<_> = attachments
                .players
                .into_iter()
                .filter(|(player, ..)| shows(*player))
                .collect();
            (!players.is_empty()).then_some(Order::WeaponAttachments(WeaponAttachments { players }))
        }
        other => Some(other),
    }
}

impl Given {
    /// The game was told these vehicle looks: those with parts or a preset it keeps, a bare one
    /// it forgets.
    fn told(&mut self, looks: &[(u32, u32, Vec<u32>)]) {
        for (id, preset, parts) in looks {
            let Some(id) = EntityId::new(u64::from(*id)) else {
                continue;
            };
            if *preset == 0 && parts.is_empty() {
                self.looked.remove(&id);
            } else {
                self.looked.insert(id);
            }
        }
    }
}

/// Whether `given` shows the entity numbered `id`.
fn shown_entity(given: &Given, id: u32) -> bool {
    EntityId::new(u64::from(id)).is_some_and(|id| given.entities.contains(&id))
}

/// A `looks` order with only the players `shows` takes.
fn players_looks(looks: Looks, shows: impl Fn(u64) -> bool) -> Option<Order> {
    let Looks { looks, variants } = looks;
    let looks: Vec<_> = looks
        .into_iter()
        .filter(|(player, ..)| shows(*player))
        .collect();
    let variants: Vec<_> = variants
        .into_iter()
        .filter(|(player, _)| shows(*player))
        .collect();
    (!looks.is_empty() || !variants.is_empty()).then_some(Order::Looks(Looks { looks, variants }))
}
