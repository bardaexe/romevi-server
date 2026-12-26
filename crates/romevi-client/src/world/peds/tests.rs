// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use serde_json::json;

use romevi_session::order::RELATIONSHIPS;

/// The relationship table in `order`, read as the session thread reads it.
fn read_relations(order: &Option<romevi_session::Order>) -> Option<super::orders::Relations> {
    order.as_ref().and_then(super::orders::read_relations)
}

#[test]
fn the_relationship_table_is_read_and_nothing_else() {
    let event = crate::world::order_from(
        RELATIONSHIPS,
        json!({"groups": {"1": "GUARDS"}, "relations": [[5, 1, 2], [0, 1, 1]]}),
    );
    assert_eq!(
        read_relations(&event),
        Some((vec![1], vec![(5, 1, 2), (0, 1, 1)]))
    );
    // A table with a row that is not one is not taken at all.
    let malformed = crate::world::order_from(
        RELATIONSHIPS,
        json!({"groups": {"1": "GUARDS"}, "relations": [[5, 1, 2], ["x"]]}),
    );
    assert_eq!(read_relations(&malformed), None);
    let other = crate::world::order_from(
        romevi_session::order::REFUSED,
        json!({"target": 2, "code": 1}),
    );
    assert_eq!(read_relations(&other), None);
}

#[test]
fn a_fight_style_is_given_once_and_given_back_on_none() {
    use super::detail::{StyleChange, style_change};
    assert_eq!(style_change(0, 0), None);
    assert_eq!(style_change(0, 7), Some(StyleChange::Set(7)));
    assert_eq!(style_change(7, 7), None);
    assert_eq!(style_change(7, 9), Some(StyleChange::Set(9)));
    assert_eq!(style_change(9, 0), Some(StyleChange::Reset));
}

#[test]
fn the_server_is_told_what_this_game_can_do_with_peds_once_a_session() {
    use romevi_session::entity::PedSupport;
    use romevi_session::packet::ToServer;
    let mut peds = super::copies::Peds::default();
    super::orders::tell_support(&mut peds, false);
    super::orders::tell_support(&mut peds, false);
    assert_eq!(
        peds.outgoing,
        [ToServer::PedSupport(PedSupport { knock_down: false })]
    );
    // A new session tells it again.
    peds.support_told = false;
    peds.outgoing.clear();
    super::orders::tell_support(&mut peds, false);
    assert_eq!(peds.outgoing.len(), 1);
}
