// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shared ped's fall and fight style in a view (protocol 41).
use super::View;
use super::tests::ped;
use crate::entity::{EntityId, PackedEntity};

#[test]
fn a_peds_fall_and_fight_style_travel() {
    use crate::entity::{Detail, KNOCK_DOWN_MAX_MS, Shared, Task};
    let guard = EntityId::new(u64::from(crate::entity::ENTITY_BASE) + 1).unwrap();
    let view = |entity: PackedEntity| View {
        number: 1,
        time: 0,
        base: 0,
        ack: 0,
        revision: 0,
        epoch: 0,
        players: vec![],
        entities: vec![(guard, Some(entity))],
    };
    let fallen = view(ped(Task::Stand));
    let read = View::decode(&fallen.encode(None), |_| None).unwrap();
    assert_eq!(read, fallen);
    let detail = read.entities[0].1.as_ref().unwrap().detail.ped().cloned();
    let detail = detail.unwrap();
    assert_eq!((detail.fall, detail.fall_ms), (2, 1500));
    assert_eq!(detail.fight_style, 0x5BA3_1D2E);
    assert!(Shared::read(guard, &ped(Task::Stand)).is_ok());
    // A fall longer than a resource may ask for is refused where a game reads it.
    let mut too_long = ped(Task::Stand);
    if let Detail::Ped(ped) = &mut too_long.detail {
        ped.fall_ms = KNOCK_DOWN_MAX_MS + 1;
    }
    assert!(Shared::read(guard, &too_long).is_err());
    assert!(View::decode(&view(too_long).encode(None), |_| None).is_err());
}
