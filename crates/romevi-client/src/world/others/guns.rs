// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which weapons a stand-in's shots are drawn for: guns only. A melee weapon, a thrown one, a
//! launcher or the stun gun fires no bullet, so a shot of theirs is not drawn as one. A weapon's
//! group is asked of the game once (`GET_WEAPONTYPE_GROUP`) and kept; a group of 0 (the game does
//! not know the weapon yet) is not kept, and is asked again next time.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::json;

use crate::game::{Game, native};

/// The weapon groups whose weapons fire bullets, as `GET_WEAPONTYPE_GROUP` gives them in this
/// game.
pub(super) mod gun_group {
    pub const PISTOL: u32 = 0x18D5_FA97;
    pub const REVOLVER: u32 = 0xBE5B_8969;
    pub const SUBMACHINE_GUN: u32 = 0xC6E9_A5C5;
    pub const MACHINE_GUN: u32 = 0x451B_04BC;
    pub const RIFLE: u32 = 0x39D5_C192;
    pub const SHOTGUN: u32 = 0x3343_1399;
    pub const SNIPER: u32 = 0xB7BB_D827;

    /// Every group above.
    pub const ALL: [u32; 7] = [
        PISTOL,
        REVOLVER,
        SUBMACHINE_GUN,
        MACHINE_GUN,
        RIFLE,
        SHOTGUN,
        SNIPER,
    ];
}

/// `GET_WEAPONTYPE_GROUP`'s answer for a weapon it does not know (yet).
pub(super) const NO_GROUP: u32 = 0;
/// The most weapons whose group is kept; when one more comes, the kept ones are forgotten and
/// asked again as they come (the game has far fewer weapons than this).
pub(super) const KEPT_WEAPONS_MOST: usize = 256;

/// Whether a weapon group's weapons fire bullets.
pub(super) fn gun_group(group: u32) -> bool {
    gun_group::ALL.contains(&group)
}

/// The weapons' groups the game gave, by weapon key.
#[derive(Debug, Default)]
pub(super) struct WeaponGroups {
    groups: HashMap<u32, u32>,
}

impl WeaponGroups {
    /// Whether `weapon` fires bullets. Its group is kept once known; one not kept yet is asked
    /// with `ask` (none: the game could not say). No weapon (0) is never a gun, and not asked.
    pub(super) fn fires_bullets(
        &mut self,
        weapon: u32,
        ask: impl FnOnce(u32) -> Option<u32>,
    ) -> bool {
        if weapon == 0 {
            return false;
        }
        if let Some(group) = self.groups.get(&weapon) {
            return gun_group(*group);
        }
        let group = ask(weapon).unwrap_or(NO_GROUP);
        if group == NO_GROUP {
            return false;
        }
        if self.groups.len() >= KEPT_WEAPONS_MOST {
            self.groups.clear();
        }
        self.groups.insert(weapon, group);
        gun_group(group)
    }

    /// How many weapons' groups are kept.
    #[cfg(test)]
    pub(super) fn kept(&self) -> usize {
        self.groups.len()
    }
}

static WEAPON_GROUPS: Mutex<Option<WeaponGroups>> = Mutex::new(None);

/// Whether the game says `weapon` is a gun: its shots are drawn as bullets. The first answer for
/// each weapon is told in the log.
pub(super) fn is_gun(game: &Game, weapon: u32) -> bool {
    let Ok(mut guard) = WEAPON_GROUPS.lock() else {
        return false;
    };
    let groups = guard.get_or_insert_with(WeaponGroups::default);
    groups.fires_bullets(weapon, |weapon| {
        let group = game.int(native!("GET_WEAPONTYPE_GROUP"), &[json!(weapon)])? as u32;
        if group != NO_GROUP {
            tracing::info!(
                "weapon {weapon:08X}: group {group:08X}; its shots are {}",
                if gun_group(group) {
                    "drawn as bullets"
                } else {
                    "not drawn (not a gun)"
                }
            );
        }
        Some(group)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made-up weapon keys: one the test's game calls a pistol, one it calls something else.
    const PISTOL_WEAPON: u32 = 0x0000_1001;
    const OTHER_WEAPON: u32 = 0x0000_1002;
    /// A made-up group that is no gun's.
    const OTHER_GROUP: u32 = 0x0000_2001;

    #[test]
    fn only_the_seven_gun_groups_fire_bullets() {
        for group in gun_group::ALL {
            assert!(gun_group(group), "{group:08X}");
        }
        assert!(!gun_group(OTHER_GROUP));
        assert!(!gun_group(NO_GROUP));
    }

    #[test]
    fn a_weapon_s_group_is_asked_once_and_kept() {
        let mut groups = WeaponGroups::default();
        let mut asked = 0;
        let mut ask = |weapon: u32| {
            asked += 1;
            Some(if weapon == PISTOL_WEAPON {
                gun_group::PISTOL
            } else {
                OTHER_GROUP
            })
        };
        assert!(groups.fires_bullets(PISTOL_WEAPON, &mut ask));
        assert!(groups.fires_bullets(PISTOL_WEAPON, &mut ask));
        assert!(!groups.fires_bullets(OTHER_WEAPON, &mut ask));
        assert!(!groups.fires_bullets(OTHER_WEAPON, &mut ask));
        assert_eq!(asked, 2, "each weapon asked once");
        assert_eq!(groups.kept(), 2);
    }

    #[test]
    fn no_weapon_is_never_asked_and_an_unknown_group_is_asked_again() {
        let mut groups = WeaponGroups::default();
        assert!(!groups.fires_bullets(0, |_| panic!("no weapon is not asked")));
        // The game does not know it yet, then it does.
        assert!(!groups.fires_bullets(PISTOL_WEAPON, |_| Some(NO_GROUP)));
        assert!(!groups.fires_bullets(PISTOL_WEAPON, |_| None));
        assert_eq!(groups.kept(), 0);
        assert!(groups.fires_bullets(PISTOL_WEAPON, |_| Some(gun_group::RIFLE)));
        assert_eq!(groups.kept(), 1);
    }

    #[test]
    fn the_kept_groups_never_pass_their_bound() {
        let mut groups = WeaponGroups::default();
        let weapons = 1..=(KEPT_WEAPONS_MOST as u32 * 2);
        for weapon in weapons {
            groups.fires_bullets(weapon, |_| Some(gun_group::SHOTGUN));
            assert!(groups.kept() <= KEPT_WEAPONS_MOST);
        }
        // Still answered right after being forgotten.
        assert!(groups.fires_bullets(1, |_| Some(gun_group::SHOTGUN)));
    }
}
