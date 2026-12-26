// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The single items resources opened or left to the game's own lock for one player
//! (`player:SetUnlock`): each rule is one resource's, over the kind's switch (`unlock_...`).
//! Between two resources' rules for one item of one player the later wins. A rule goes when its
//! resource takes it back (`nil`) or stops, and when its player leaves.

use romevi_natives::unlocks::kind_of;
use romevi_session::PlayerId;
use romevi_session::order::{MAX_ITEM_UNLOCKS, Order, Unlocks};
use std::collections::{BTreeMap, BTreeSet};

/// Why a rule was not set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// No player of this id is here.
    Gone,
    /// The id is no item of a known kind: a feature of the game, a story step, something sold
    /// with an edition of the game, or a mistyped name.
    UnknownItem,
    /// The player has [`MAX_ITEM_UNLOCKS`] items with a rule.
    Limit,
}

/// One resource's rule: open or the game's own lock, and when it was set (a count, not a time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rule {
    open: bool,
    set_at: u64,
}

/// One player's rules by item, then by resource, and how often what they come to changed.
#[derive(Debug, Default)]
struct Theirs {
    items: BTreeMap<u32, BTreeMap<String, Rule>>,
    revision: u64,
}

/// The latest rule of one item.
fn latest(by_resource: &BTreeMap<String, Rule>) -> Option<bool> {
    let rule = by_resource.values().max_by_key(|rule| rule.set_at)?;
    Some(rule.open)
}

/// Every resource's rules.
#[derive(Debug, Default)]
pub(crate) struct ItemRules {
    players: BTreeMap<PlayerId, Theirs>,
    /// How many rules were set so far: what tells the later of two apart.
    count: u64,
}

impl ItemRules {
    /// `resource` opens `item` for `player` or leaves it to the game's own lock (`Some`), or
    /// takes its rule back (`None`). Whether what the player's game is told changed.
    pub(crate) fn set(
        &mut self,
        resource: &str,
        player: PlayerId,
        item: u32,
        open: Option<bool>,
    ) -> Result<bool, Refused> {
        if kind_of(item).is_none() {
            return Err(Refused::UnknownItem);
        }
        self.put(resource, player, item, open)
    }

    /// [`ItemRules::set`] for an item that is known.
    fn put(
        &mut self,
        resource: &str,
        player: PlayerId,
        item: u32,
        open: Option<bool>,
    ) -> Result<bool, Refused> {
        let before = self.of(player, item);
        match open {
            Some(open) => {
                let theirs = self.players.entry(player).or_default();
                if theirs.items.len() >= MAX_ITEM_UNLOCKS && !theirs.items.contains_key(&item) {
                    return Err(Refused::Limit);
                }
                self.count += 1;
                let rule = Rule {
                    open,
                    set_at: self.count,
                };
                let by_resource = theirs.items.entry(item).or_default();
                by_resource.insert(resource.to_owned(), rule);
            }
            None => self.take_back(resource, player, item),
        }
        let changed = self.of(player, item) != before;
        if changed && let Some(theirs) = self.players.get_mut(&player) {
            theirs.revision += 1;
        }
        Ok(changed)
    }

    /// `resource`'s rule for `item` goes, and the item with its last rule.
    fn take_back(&mut self, resource: &str, player: PlayerId, item: u32) {
        let Some(theirs) = self.players.get_mut(&player) else {
            return;
        };
        if let Some(by_resource) = theirs.items.get_mut(&item) {
            by_resource.remove(resource);
            if by_resource.is_empty() {
                theirs.items.remove(&item);
            }
        }
    }

    /// The rule in force for `item` in `player`'s game.
    pub(crate) fn of(&self, player: PlayerId, item: u32) -> Option<bool> {
        latest(self.players.get(&player)?.items.get(&item)?)
    }

    /// Every rule in force for `player`, by item.
    pub(crate) fn all(&self, player: PlayerId) -> BTreeMap<u32, bool> {
        let items = self.players.get(&player).map(|theirs| &theirs.items);
        items
            .into_iter()
            .flatten()
            .filter_map(|(item, by_resource)| Some((*item, latest(by_resource)?)))
            .collect()
    }

    /// How often what `player`'s game is told changed: what a push stream compares to know
    /// whether it sent the newest. 0 for a player who never had a rule.
    pub(crate) fn revision(&self, player: PlayerId) -> u64 {
        self.players
            .get(&player)
            .map_or(0, |theirs| theirs.revision)
    }

    /// The order that tells `player`'s game all its rules.
    pub(crate) fn order(&self, player: PlayerId) -> Order {
        let (open, closed): (Vec<_>, Vec<_>) =
            self.all(player).into_iter().partition(|(_, open)| *open);
        let ids = |rules: Vec<(u32, bool)>| rules.into_iter().map(|(item, _)| item).collect();
        Order::Unlocks(Unlocks {
            on: ids(open),
            off: ids(closed),
        })
    }

    /// `resource` stopped: its rules go. The players whose games are told something else now.
    pub(crate) fn stopped(&mut self, resource: &str) -> BTreeSet<PlayerId> {
        let mut changed = BTreeSet::new();
        for (player, theirs) in &mut self.players {
            let mut differs = false;
            theirs.items.retain(|_, by_resource| {
                let before = latest(by_resource);
                by_resource.remove(resource);
                differs |= latest(by_resource) != before;
                !by_resource.is_empty()
            });
            if differs {
                theirs.revision += 1;
                changed.insert(*player);
            }
        }
        changed
    }

    /// `player` left: their rules go.
    pub(crate) fn forget(&mut self, player: PlayerId) {
        self.players.remove(&player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_natives::joaat;

    const ONE: PlayerId = PlayerId::new(1);
    const TWO: PlayerId = PlayerId::new(2);

    fn rim(number: u32) -> u32 {
        joaat(&format!("vehiclemod_rim_donk_{number:03}"))
    }

    #[test]
    fn a_player_s_rules_are_theirs_and_the_later_resource_wins() {
        let mut rules = ItemRules::default();
        assert_eq!(rules.revision(ONE), 0);
        assert_eq!(rules.set("shop", ONE, rim(1), Some(true)), Ok(true));
        assert_eq!(rules.set("shop", ONE, rim(2), Some(false)), Ok(true));
        assert_eq!(
            (rules.of(ONE, rim(1)), rules.of(TWO, rim(1))),
            (Some(true), None)
        );
        assert_eq!(rules.revision(ONE), 2);
        assert_eq!((rules.revision(TWO), rules.all(TWO).len()), (0, 0));
        // The same again changes nothing a game is told.
        assert_eq!(rules.set("shop", ONE, rim(1), Some(true)), Ok(false));
        assert_eq!(rules.set("race", ONE, rim(1), Some(false)), Ok(true));
        assert_eq!(rules.of(ONE, rim(1)), Some(false));
        assert_eq!(
            rules.order(ONE),
            Order::Unlocks(Unlocks {
                on: Vec::new(),
                off: rules.all(ONE).into_keys().collect(),
            })
        );
        // Taken back: the shop's counts again; a rule never set is no change.
        assert_eq!(rules.set("race", ONE, rim(1), None), Ok(true));
        assert_eq!(rules.of(ONE, rim(1)), Some(true));
        assert_eq!(rules.set("race", ONE, rim(1), None), Ok(false));
        assert_eq!(rules.set("race", TWO, rim(1), None), Ok(false));
    }

    #[test]
    fn rules_go_with_their_resource_and_their_player() {
        let mut rules = ItemRules::default();
        rules.set("shop", ONE, rim(1), Some(true)).unwrap();
        rules.set("race", ONE, rim(1), Some(true)).unwrap();
        rules.set("race", TWO, rim(1), Some(true)).unwrap();
        // Player one is still told "open", by the shop.
        assert_eq!(rules.stopped("race"), BTreeSet::from([TWO]));
        assert_eq!(
            (rules.of(ONE, rim(1)), rules.of(TWO, rim(1))),
            (Some(true), None)
        );
        // Their stream still learns that the last rule went.
        assert_eq!(rules.revision(TWO), 2);
        assert_eq!(
            rules.order(TWO),
            Order::Unlocks(Unlocks {
                on: Vec::new(),
                off: Vec::new(),
            })
        );
        rules.forget(ONE);
        assert_eq!((rules.of(ONE, rim(1)), rules.revision(ONE)), (None, 0));
    }

    #[test]
    fn only_items_of_a_known_kind_take_a_rule() {
        let mut rules = ItemRules::default();
        for name in [
            "unlock_gtaplus",
            "weaponkit_pistol_military_bonus_jason_01",
            "no such item",
        ] {
            assert_eq!(
                rules.set("shop", ONE, joaat(name), Some(true)),
                Err(Refused::UnknownItem),
                "{name}"
            );
        }
        assert_eq!(rules.revision(ONE), 0);
    }

    #[test]
    fn one_player_has_so_many_items_and_no_more() {
        let mut rules = ItemRules::default();
        let last = MAX_ITEM_UNLOCKS as u32;
        for item in 1..=last {
            assert_eq!(rules.put("shop", ONE, item, Some(true)), Ok(true));
        }
        assert_eq!(
            rules.put("shop", ONE, last + 1, Some(true)),
            Err(Refused::Limit)
        );
        assert_eq!(rules.all(ONE).len(), MAX_ITEM_UNLOCKS);
        // One of them may still change, another player has their own, and one given back
        // leaves room.
        assert_eq!(rules.put("race", ONE, 1, Some(false)), Ok(true));
        assert_eq!(rules.put("shop", TWO, last + 1, Some(true)), Ok(true));
        assert_eq!(rules.put("shop", ONE, 2, None), Ok(true));
        assert_eq!(rules.put("shop", ONE, last + 1, Some(true)), Ok(true));
        // The whole list fits one packet, whatever its ids.
        let widest: Vec<u32> = (0..last).map(|step| u32::MAX - step).collect();
        let order = Order::Unlocks(Unlocks {
            on: widest,
            off: Vec::new(),
        });
        assert!(
            romevi_session::packet::ToClient::Order(order)
                .encode()
                .is_ok()
        );
    }
}
