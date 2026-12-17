// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Weapons a resource defined (`Weapon.Define`) go through the referee like any other shot.
use super::*;
use romevi_script::{FightRule, WeaponVariant};
use romevi_session::PlayerId;
use romevi_session::packet::Hit;

/// A pistol's key, as the table has it.
const PISTOL: u32 = 0x6370_1876;
/// `SKEL_Head`'s tag.
const HEAD: u32 = 0x34C5_3E77;

fn standing_at(position: [f32; 3]) -> Standing {
    let mut standing = Standing::default();
    standing.history.push(0, position);
    standing
}

fn pistol_shot(point: [f32; 3], bone: u32) -> Shot {
    Shot {
        seen: 0,
        weapon: PISTOL,
        origin: [0.0, 0.0, 1.0],
        direction: [1.0, 0.0, 0.0],
        hit: Hit {
            target: 2,
            point,
            bone,
        },
    }
}

fn hold(rules: &mut Rules, damage: Option<f32>, range: Option<f32>) {
    rules.change(
        "armory",
        FightRule::Variant {
            player: 1,
            weapon: PISTOL,
            variant: Some(WeaponVariant {
                name: "heavy_pistol".into(),
                damage,
                range,
                headshot: 2.0,
            }),
        },
    );
}

#[test]
fn a_defined_weapon_takes_its_own_damage_range_and_headshot() {
    let near = standing_at([0.0; 3]);
    let far = standing_at([5.0, 0.0, 0.0]);
    let shooter = Fighter::player(PlayerId::new(1), &near, Some([0.0; 3]));
    let target = Fighter::player(PlayerId::new(2), &far, Some([5.0, 0.0, 0.0]));
    let body = pistol_shot([5.0, 0.0, 1.0], 0);
    let head = pistol_shot([5.0, 0.0, 1.0], HEAD);
    let mut rules = Rules::default();
    assert_eq!(judge(&head, 0, 200, &shooter, &target, &rules), Ok(25.0));
    hold(&mut rules, Some(40.0), None);
    assert_eq!(judge(&body, 0, 200, &shooter, &target, &rules), Ok(40.0));
    assert_eq!(judge(&head, 0, 200, &shooter, &target, &rules), Ok(80.0));
    // The other player's shots, and another weapon's, stay the table's.
    let other = Fighter::player(PlayerId::new(2), &near, Some([0.0; 3]));
    let them = Fighter::player(PlayerId::new(3), &far, Some([5.0, 0.0, 0.0]));
    assert_eq!(judge(&body, 0, 200, &other, &them, &rules), Ok(25.0));
    // No damage of its own: the base weapon's (a resource's SetWeaponDamage included).
    hold(&mut rules, None, Some(3.0));
    assert_eq!(
        judge(&body, 0, 200, &shooter, &target, &rules),
        Err(Refusal::Range)
    );
    hold(&mut rules, None, Some(10.0));
    assert_eq!(judge(&head, 0, 200, &shooter, &target, &rules), Ok(50.0));
    // Put away, and when its resource stops: the table again.
    rules.change(
        "armory",
        FightRule::Variant {
            player: 1,
            weapon: 0,
            variant: None,
        },
    );
    assert_eq!(judge(&head, 0, 200, &shooter, &target, &rules), Ok(25.0));
    hold(&mut rules, Some(40.0), None);
    rules.stopped("armory");
    assert_eq!(judge(&body, 0, 200, &shooter, &target, &rules), Ok(25.0));
}
