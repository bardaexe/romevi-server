// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::resource::Event;
use serde_json::json;

use romevi_session::order::RELATIONSHIPS;

/// The relationship table in `event`, read as the session thread reads it.
fn read_relations(event: &Event) -> Option<super::orders::Relations> {
    romevi_session::Order::from_event(event).and_then(|order| super::orders::read_relations(&order))
}

#[test]
fn the_relationship_table_is_read_and_nothing_else() {
    let event = Event::new(
        RELATIONSHIPS,
        vec![json!({"groups": {"1": "GUARDS"}, "relations": [[5, 1, 2], [0, 1, 1]]})],
    )
    .unwrap();
    assert_eq!(
        read_relations(&event),
        Some((vec![1], vec![(5, 1, 2), (0, 1, 1)]))
    );
    // A table with a row that is not one is not taken at all.
    let malformed = Event::new(
        RELATIONSHIPS,
        vec![json!({"groups": {"1": "GUARDS"}, "relations": [[5, 1, 2], ["x"]]})],
    )
    .unwrap();
    assert_eq!(read_relations(&malformed), None);
    let other = Event::new("romevi:damage", vec![json!({})]).unwrap();
    assert_eq!(read_relations(&other), None);
}
