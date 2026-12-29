// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game is told of the looks of what it shows, and only of that: the players' looks
//! (`Order::Looks`), their weapon attachments (`Order::WeaponAttachments`), where they sit
//! (`Order::Sits`), who carries whom (`Order::Carries`) and the shared vehicles' looks
//! (`Order::VehicleLooks`, or `Order::VehicleParts` for a game that said it fits everything).
//!
//! Each game's [`Given`] is what its last view showed. A look that changes is told only to the
//! games that show its subject; one that comes into a game's view is told then, as it is now. A
//! push stream that opens starts with nothing given, so its game is told the looks of
//! everything it is shown as its first view comes. A game keeps the looks it was told by id: a
//! vehicle that lost its look while out of view is told it has none when it comes back, and so
//! is a player who stood up. A carry is told while the game shows both players.
use std::collections::{BTreeMap, BTreeSet};

use romevi_session::entity::EntityId;
use romevi_session::order::{
    Carries, Fastened, Fastening, Looks, Sits, Spared, VehicleLooks, WeaponAttachments,
};
use romevi_session::sit::Sit;
use romevi_session::{Order, PlayerId};

/// The most a game is told its player cannot hurt: more are never near one player, and it bounds the
/// order.
const MOST_SPARED: usize = 512;

/// What each game was shown at its last view, and the vehicles it was told a look of.
#[derive(Debug, Default)]
pub(crate) struct Scope {
    games: BTreeMap<PlayerId, Given>,
    /// Whether a vehicle's look, a sit, a carry or a fastening was ever decided on this server: until then
    /// nothing can have to be told of what comes into a view.
    decided: bool,
}

/// One game's part.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Given {
    pub(crate) players: BTreeSet<PlayerId>,
    pub(crate) entities: BTreeSet<EntityId>,
    /// The vehicles this game was told a look of that it may still keep.
    looked: BTreeSet<EntityId>,
    /// The players this game was told a sit of that it may still keep.
    seated: BTreeSet<PlayerId>,
    /// The carries this game was told last, `(carrier, carried)`.
    carries: Vec<(u64, u64)>,
    /// The fastenings this game was told last.
    fastened: Vec<Fastening>,
    /// Whom its player cannot hurt, as this game was told last; none before the first word.
    spared: Option<Vec<u64>>,
}

/// What came into a game's view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Entered {
    pub(crate) entities: Vec<EntityId>,
    pub(crate) players: Vec<PlayerId>,
    /// Whether a player left the view.
    pub(crate) players_left: bool,
}

impl Entered {
    /// Nothing came into the view, and no player left it.
    pub(crate) fn is_empty(&self) -> bool {
        self.entities.is_empty() && self.players.is_empty() && !self.players_left
    }
}

impl Scope {
    /// `order` was decided. Called before the order is cut for any of them, so a
    /// view that did not yet show its subject then sees that there is something to tell.
    pub(crate) fn note(&mut self, order: &Order) {
        self.decided |= matches!(
            order,
            Order::VehicleLooks(_)
                | Order::VehicleParts(_)
                | Order::Sits(_)
                | Order::Carries(_)
                | Order::Fastened(_)
        );
    }

    /// Whether a game may have to be told something of a view where this `entered` (or left):
    /// what it is told is read from the world, under its lock.
    pub(crate) fn may_tell(&self, entered: &Entered) -> bool {
        self.decided && !entered.is_empty()
    }

    /// `viewer`'s view shows `players` and `entities` now: what came into it.
    pub(crate) fn shows(
        &mut self,
        viewer: PlayerId,
        players: BTreeSet<PlayerId>,
        entities: BTreeSet<EntityId>,
    ) -> Entered {
        let given = self.games.entry(viewer).or_default();
        let entered = Entered {
            entities: entities.difference(&given.entities).copied().collect(),
            players: players.difference(&given.players).copied().collect(),
            players_left: given.players.difference(&players).next().is_some(),
        };
        given.players = players;
        given.entities = entities;
        entered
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

    /// What `viewer`'s game is told of where the players who `entered` its view sit, `sit`
    /// giving each one's: those who sit, and none for each who stands but whose sit the game was
    /// told before; at most `per_order` in an order.
    pub(crate) fn entered_sits(
        &mut self,
        viewer: PlayerId,
        entered: &Entered,
        (sit, per_order): (impl Fn(PlayerId) -> Option<Sit>, usize),
    ) -> Vec<Order> {
        let Some(given) = self.games.get_mut(&viewer) else {
            return Vec::new();
        };
        let sits: Vec<(u64, Option<Sit>)> = entered
            .players
            .iter()
            .map(|id| (id.get(), sit(*id)))
            .filter(|(id, sit)| sit.is_some() || given.seated.contains(&PlayerId::new(*id)))
            .collect();
        given.told_sits(&sits);
        sits.chunks(per_order.max(1))
            .map(|chunk| {
                Order::Sits(Sits {
                    players: chunk.to_vec(),
                })
            })
            .collect()
    }

    /// The carries `viewer`'s game is told when these `pairs` are all there are: those whose two
    /// players it shows (or is one of); none when it was told the same last.
    pub(crate) fn carries(&mut self, viewer: PlayerId, pairs: &[(u64, u64)]) -> Option<Order> {
        let given = self.games.get_mut(&viewer)?;
        let shows = |id: u64| id == viewer.get() || given.players.contains(&PlayerId::new(id));
        let pairs: Vec<(u64, u64)> = pairs
            .iter()
            .copied()
            .filter(|(carrier, carried)| shows(*carrier) && shows(*carried))
            .collect();
        if pairs == given.carries {
            return None;
        }
        given.carries.clone_from(&pairs);
        Some(Order::Carries(Carries { pairs }))
    }

    /// The fastenings `viewer`'s game is told when `all` are all there are: those whose subject
    /// and target it shows (or is); none when it was told the same last.
    pub(crate) fn fastened(&mut self, viewer: PlayerId, all: &[Fastening]) -> Option<Order> {
        let given = self.games.get_mut(&viewer)?;
        let shows = |id: u64| id == viewer.get() || given.shows(id);
        let all: Vec<Fastening> = all
            .iter()
            .copied()
            .filter(|fastening| shows(fastening.subject) && shows(fastening.target))
            .collect();
        if all == given.fastened {
            return None;
        }
        given.fastened.clone_from(&all);
        Some(Order::Fastened(Fastened { all }))
    }

    /// What `viewer`'s game is told when its player cannot hurt `all`: those of them it shows, and
    /// nothing of anyone else; none when it was told the same last. The first word since its push
    /// stream opened is always told, nobody too: the game may keep what an earlier stream said.
    pub(crate) fn spared(&mut self, viewer: PlayerId, all: Vec<u64>) -> Option<Order> {
        let given = self.games.get_mut(&viewer)?;
        let mut targets = all;
        targets.retain(|id| given.shows(*id));
        targets.truncate(MOST_SPARED);
        if given.spared.as_ref() == Some(&targets) {
            return None;
        }
        given.spared = Some(targets.clone());
        Some(Order::Spared(Spared { targets }))
    }

    /// `order` as `viewer`'s game is told it: of the looks it carries, those of what the game
    /// shows (and the game's own player's); none when none is left. Other orders pass whole.
    pub(crate) fn scoped(&mut self, viewer: PlayerId, order: Order) -> Option<Order> {
        let told = match order {
            Order::VehicleLooks(told) => told,
            Order::VehicleParts(mut told) => {
                let given = self.games.get(&viewer)?;
                told.vehicles.retain(|one| shown_entity(given, one.entity));
                return (!told.vehicles.is_empty()).then_some(Order::VehicleParts(told));
            }
            Order::Sits(told) => return self.sits(viewer, told),
            Order::Carries(told) => return self.carries(viewer, &told.pairs),
            Order::Fastened(told) => return self.fastened(viewer, &told.all),
            order => {
                let players = self.players(viewer);
                return cut_players(order, viewer, &players);
            }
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

    /// The sits of `told` that `viewer`'s game is told: of the players it shows, and its own.
    fn sits(&mut self, viewer: PlayerId, told: Sits) -> Option<Order> {
        let given = self.games.get_mut(&viewer)?;
        let players: Vec<_> = told
            .players
            .into_iter()
            .filter(|(id, _)| *id == viewer.get() || given.players.contains(&PlayerId::new(*id)))
            .collect();
        given.told_sits(&players);
        (!players.is_empty()).then_some(Order::Sits(Sits { players }))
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
    /// Whether the game shows `id`: a player, or a shared entity by its id.
    fn shows(&self, id: u64) -> bool {
        match EntityId::new(id) {
            Some(entity) => self.entities.contains(&entity),
            None => self.players.contains(&PlayerId::new(id)),
        }
    }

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

impl Given {
    /// The game was told these sits: it keeps those of players who sit.
    fn told_sits(&mut self, sits: &[(u64, Option<Sit>)]) {
        for (id, sit) in sits {
            let id = PlayerId::new(*id);
            if sit.is_some() {
                self.seated.insert(id);
            } else {
                self.seated.remove(&id);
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
    let Looks {
        looks,
        variants,
        heights,
    } = looks;
    let looks: Vec<_> = looks
        .into_iter()
        .filter(|(player, ..)| shows(*player))
        .collect();
    let variants: Vec<_> = variants
        .into_iter()
        .filter(|(player, _)| shows(*player))
        .collect();
    let heights: Vec<_> = heights
        .into_iter()
        .filter(|(player, _)| shows(*player))
        .collect();
    (!looks.is_empty() || !variants.is_empty()).then_some(Order::Looks(Looks {
        looks,
        variants,
        heights,
    }))
}
