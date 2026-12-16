// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::resource::Event;
use serde_json::json;

use super::orders::{RELATIONSHIPS, read_relations};

#[test]
fn the_relationship_table_is_read_and_nothing_else() {
    let event = Event::new(
        RELATIONSHIPS,
        vec![json!({"groups": {"1": "GUARDS"}, "relations": [[5, 1, 2], [0, 1, 1], ["x"]]})],
    )
    .unwrap();
    assert_eq!(
        read_relations(&event),
        Some((vec![1], vec![(5, 1, 2), (0, 1, 1)]))
    );
    let other = Event::new("romevi:damage", vec![json!({})]).unwrap();
    assert_eq!(read_relations(&other), None);
}
