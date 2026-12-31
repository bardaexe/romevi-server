// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use std::collections::BTreeMap;

/// Where the pretend image starts.
const BASE: u64 = 0x1_4000_0000;
/// Where the pretend heap's pieces are laid out, apart from each other.
const MANAGER_AT: u64 = 0x2_0000_0000;
const NODE_AT: u64 = 0x2_0001_0000;
const RULES_AT: u64 = 0x2_0002_0000;
const RULE_AT: u64 = 0x2_0003_0000;
const OTHER_RULE_AT: u64 = 0x2_0004_0000;
const CONDITION_AT: u64 = 0x2_0005_0000;
const ARRAY_AT: u64 = 0x2_0006_0000;
/// The count the pretend game keeps.
const GAME_COUNT: u16 = 12;
/// A rule kind that is not "any of".
const OTHER_KIND: u32 = 1;

/// Bytes laid out by a test; everything else is unreadable.
#[derive(Default)]
struct Pretend(BTreeMap<u64, u8>);

impl Pretend {
    fn put(&mut self, address: u64, bytes: &[u8]) {
        for (index, byte) in bytes.iter().enumerate() {
            self.0.insert(address + index as u64, *byte);
        }
    }

    fn put_u64(&mut self, address: u64, value: u64) {
        self.put(address, &value.to_le_bytes());
    }

    fn put_u32(&mut self, address: u64, value: u32) {
        self.put(address, &value.to_le_bytes());
    }

    fn put_u16(&mut self, address: u64, value: u16) {
        self.put(address, &value.to_le_bytes());
    }

    /// A HUD whose card's node has `kinds` rules, in order; each "any of" one has the condition.
    fn hud(kinds: &[u32]) -> Self {
        let mut memory = Self::default();
        memory.put_u64(BASE + MANAGER, MANAGER_AT);
        let slot_at = MANAGER_AT + MANAGER_NODES + u64::from(VEHICLE_NAME_SLOT) * POINTER;
        memory.put_u64(slot_at, NODE_AT);
        memory.put_u32(NODE_AT + node::KIND, node::VISIBILITY);
        memory.put_u32(NODE_AT + node::SLOT, VEHICLE_NAME_SLOT);
        memory.put_u64(NODE_AT + node::RULES, RULES_AT);
        memory.put_u16(NODE_AT + node::RULE_COUNT, kinds.len() as u16);
        for (index, kind) in kinds.iter().enumerate() {
            let rule = if *kind == rule::ANY_OF {
                RULE_AT
            } else {
                OTHER_RULE_AT
            };
            memory.put_u64(RULES_AT + index as u64 * POINTER, rule);
            memory.put_u32(rule + rule::KIND, *kind);
        }
        memory.put_u64(RULE_AT + rule::CONDITION, CONDITION_AT);
        memory.put_u64(CONDITION_AT, BASE + ANY_OF_VTABLE);
        memory.put_u64(CONDITION_AT + condition::ARRAY, ARRAY_AT);
        memory.put_u16(CONDITION_AT + condition::COUNT, GAME_COUNT);
        memory
    }
}

impl Reads for Pretend {
    fn bytes<const N: usize>(&self, address: u64) -> Option<[u8; N]> {
        let mut out = [0u8; N];
        for (index, byte) in out.iter_mut().enumerate() {
            *byte = *self.0.get(&(address + index as u64))?;
        }
        Some(out)
    }

    fn at(&self, offset: u64) -> u64 {
        BASE + offset
    }
}

#[test]
fn the_count_is_learnt_once_and_only_when_the_game_could_have_it() {
    let mut card = Card::new();
    assert_eq!(card.state(GAME_COUNT), State::Unknown);
    // 0 or over the bound: not learnt.
    card.learn(0);
    card.learn(MAX_CONDITIONS + 1);
    assert_eq!(card.game_count(), None);
    card.learn(MAX_CONDITIONS);
    assert_eq!(card.game_count(), Some(MAX_CONDITIONS));
    // Learnt once: a later count does not replace it.
    card.learn(GAME_COUNT);
    assert_eq!(card.game_count(), Some(MAX_CONDITIONS));
}

#[test]
fn only_the_learnt_count_and_zero_are_changed() {
    let mut card = Card::new();
    // Before anything is learnt, nothing is written, not even to show a card at 0.
    assert_eq!(card.state(0), State::Unknown);
    assert_eq!(card.change(0, State::Shown), None);
    card.learn(GAME_COUNT);
    assert_eq!(card.state(GAME_COUNT), State::Shown);
    assert_eq!(card.state(0), State::Hidden);
    assert_eq!(card.state(GAME_COUNT - 1), State::Unknown);
    assert_eq!(card.change(GAME_COUNT, State::Hidden), Some(0));
    assert_eq!(card.change(0, State::Shown), Some(GAME_COUNT));
    // Already as wanted, or neither count: nothing to write.
    assert_eq!(card.change(GAME_COUNT, State::Shown), None);
    assert_eq!(card.change(0, State::Hidden), None);
    assert_eq!(card.change(GAME_COUNT + 1, State::Hidden), None);
    assert_eq!(card.change(GAME_COUNT, State::Unknown), None);
}

#[test]
fn the_one_any_of_rule_is_found_among_the_node_s_rules() {
    let memory = Pretend::hud(&[OTHER_KIND, rule::ANY_OF, OTHER_KIND]);
    assert_eq!(
        find(&memory),
        Ok((CONDITION_AT + condition::COUNT, GAME_COUNT))
    );
    assert_eq!(
        find(&Pretend::hud(&[rule::ANY_OF])).map(|(_, count)| count),
        Ok(GAME_COUNT)
    );
}

#[test]
fn no_rule_or_two_any_of_rules_are_left_alone() {
    assert_eq!(find(&Pretend::hud(&[OTHER_KIND])), Err(Missing::Rule));
    assert_eq!(
        find(&Pretend::hud(&[rule::ANY_OF, OTHER_KIND, rule::ANY_OF])),
        Err(Missing::Rule)
    );
    // No rules at all, or more than are looked through: not the node expected.
    assert_eq!(find(&Pretend::hud(&[])), Err(Missing::Node));
    let many = vec![OTHER_KIND; usize::from(MAX_RULES) + 1];
    assert_eq!(find(&Pretend::hud(&many)), Err(Missing::Node));
}

#[test]
fn a_node_or_a_condition_not_as_expected_is_left_alone() {
    assert_eq!(find(&Pretend::default()), Err(Missing::Manager));
    let mut wrong_slot = Pretend::hud(&[rule::ANY_OF]);
    wrong_slot.put_u32(NODE_AT + node::SLOT, VEHICLE_NAME_SLOT + 1);
    assert_eq!(find(&wrong_slot), Err(Missing::Node));
    let mut wrong_kind = Pretend::hud(&[rule::ANY_OF]);
    wrong_kind.put_u32(NODE_AT + node::KIND, node::VISIBILITY + 1);
    assert_eq!(find(&wrong_kind), Err(Missing::Node));
    let mut wrong_vtable = Pretend::hud(&[rule::ANY_OF]);
    wrong_vtable.put_u64(CONDITION_AT, BASE + ANY_OF_VTABLE + POINTER);
    assert_eq!(find(&wrong_vtable), Err(Missing::Condition));
    let mut no_array = Pretend::hud(&[rule::ANY_OF]);
    no_array.put_u64(CONDITION_AT + condition::ARRAY, 0);
    assert_eq!(find(&no_array), Err(Missing::Condition));
}

#[test]
fn the_card_s_slot_is_none_of_the_other_elements() {
    for element in super::super::Element::ALL {
        assert_ne!(
            element.layout().slot,
            VEHICLE_NAME_SLOT,
            "{}",
            element.name()
        );
    }
}
