// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's default weapon table: how much a hit with each weapon takes, in points of a
//! 100-point health bar (scaled to the victim's own maximum health when applied).
//!
//! Weapons are the game's keys (joaat of each `WEAPONSPEC_*` name), grouped by class as
//! vicehook's weapon list has them (MIT, Ethan Aldrich: `external/vicehook/menu/weaponlist.h`).
//! A weapon the table does not know does [`Class::Unknown`]'s damage. Resources change any
//! weapon's damage with `SetWeaponDamage`.

/// What kind of weapon it is: its damage, and whether it reaches only arm's length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    Unarmed,
    Melee,
    Pistol,
    Revolver,
    Smg,
    Shotgun,
    Assault,
    Tactical,
    Sniper,
    MachineGun,
    Launcher,
    Thrown,
    Special,
    Unknown,
}

impl Class {
    /// Points of a 100-point bar one hit takes.
    pub(crate) const fn damage(self) -> f32 {
        match self {
            Self::Unarmed => 8.0,
            Self::Melee => 20.0,
            Self::Pistol => 25.0,
            Self::Revolver => 45.0,
            Self::Smg => 18.0,
            Self::Shotgun => 60.0,
            Self::Assault => 25.0,
            Self::Tactical => 30.0,
            Self::Sniper => 90.0,
            Self::MachineGun => 22.0,
            Self::Launcher => 100.0,
            Self::Thrown => 50.0,
            Self::Special => 30.0,
            Self::Unknown => 20.0,
        }
    }

    /// Whether a hit needs the attacker within arm's reach of the victim.
    pub(crate) const fn close(self) -> bool {
        matches!(self, Self::Unarmed | Self::Melee)
    }
}

const PISTOLS: [u32; 8] = [
    0x6370_1876,
    0x29EB_8AE0,
    0x362C_337E,
    0x58A6_DAA2,
    0x5875_B5DC,
    0x7F02_43FE,
    0x9FCA_D864,
    0xA0F6_D6A7,
];
const REVOLVERS: [u32; 5] = [
    0x6390_0E61,
    0xB094_2FB7,
    0x796A_1F2A,
    0xA96D_4140,
    0x40C2_BFB8,
];
const SMGS: [u32; 8] = [
    0x78F7_8BAD,
    0x5EA6_E528,
    0x3B20_9582,
    0x42A2_194A,
    0x9B87_7501,
    0xEDDA_1BF8,
    0x241C_85A2,
    0x817F_229B,
];
const SHOTGUNS: [u32; 12] = [
    0x73C0_E6BD,
    0xF238_661C,
    0x2E40_179C,
    0xA4C5_1AAE,
    0x218C_BD7D,
    0x8A47_693C,
    0x6231_5124,
    0x6EE1_85AC,
    0xDD26_FA33,
    0xE33B_F980,
    0x3A7F_4DE1,
    0xF6A4_9C8C,
];
const ASSAULT: [u32; 7] = [
    0xD20C_3144,
    0xA13B_CF8E,
    0x298D_4E30,
    0x1CDD_313E,
    0x01B4_2DD9,
    0x5DD5_E66D,
    0xB371_B958,
];
const TACTICAL: [u32; 5] = [
    0xE685_E32F,
    0xACBF_3E81,
    0xCF33_9C0D,
    0x7708_0F3E,
    0x5694_B416,
];
const SNIPERS: [u32; 5] = [
    0xF6F0_83A9,
    0x2F82_4957,
    0x13A8_DC79,
    0x3DB0_3763,
    0xC4E9_D4ED,
];
const MACHINE_GUNS: [u32; 2] = [0xD188_2243, 0xF2FB_85F4];
const LAUNCHERS: [u32; 5] = [
    0x9C77_67FE,
    0x7115_D13A,
    0x1FEF_3CBD,
    0x5DDF_8E20,
    0x9A60_5B86,
];
const THROWN: [u32; 4] = [0x82AC_E2D4, 0xC24E_18BF, 0x517A_B3F0, 0x25EA_E03C];
const SPECIAL: [u32; 2] = [0xCECD_88AB, 0xF591_E1D5];
const MELEE: [u32; 33] = [
    0xA856_495A,
    0x29E4_8687,
    0x3043_58ED,
    0xE957_8D10,
    0x8D61_85FC,
    0x98E7_9C22,
    0x3BB4_EDF6,
    0xF59F_9D17,
    0x573F_E73A,
    0xD5B2_8DE0,
    0x92B2_4A47,
    0x4969_611C,
    0xD39B_ACD9,
    0xEC26_DA4A,
    0xBB98_E9A9,
    0x1F1A_340C,
    0x6B99_2EEE,
    0xED6E_6008,
    0x72E7_B75C,
    0x2EDA_FB4B,
    0xDC97_2F17,
    0x2ADA_4BA0,
    0x25DC_BACC,
    0xFB1F_3128,
    0x57DF_654F,
    0xCD41_EFD4,
    0x027D_F103,
    0x44B3_E022,
    0xA17B_7528,
    0x3DEF_9F33,
    0xC64C_C482,
    0x8A54_5EC9,
    0x6531_E559,
];

/// The class of a weapon key; 0 is no weapon in hand.
pub(crate) fn class(weapon: u32) -> Class {
    let lists: [(&[u32], Class); 12] = [
        (&PISTOLS, Class::Pistol),
        (&REVOLVERS, Class::Revolver),
        (&SMGS, Class::Smg),
        (&SHOTGUNS, Class::Shotgun),
        (&ASSAULT, Class::Assault),
        (&TACTICAL, Class::Tactical),
        (&SNIPERS, Class::Sniper),
        (&MACHINE_GUNS, Class::MachineGun),
        (&LAUNCHERS, Class::Launcher),
        (&THROWN, Class::Thrown),
        (&SPECIAL, Class::Special),
        (&MELEE, Class::Melee),
    ];
    if weapon == 0 {
        return Class::Unarmed;
    }
    lists
        .iter()
        .find(|(keys, _)| keys.contains(&weapon))
        .map_or(Class::Unknown, |(_, class)| *class)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_weapon_has_one_class_and_unknown_ones_a_default() {
        assert_eq!(class(0), Class::Unarmed);
        assert_eq!(class(0x6370_1876), Class::Pistol);
        assert_eq!(class(0xF6F0_83A9), Class::Sniper);
        assert_eq!(class(0xA856_495A), Class::Melee);
        assert_eq!(class(0x1234_5678), Class::Unknown);
        assert!(class(0xA856_495A).close() && !class(0x6370_1876).close());
        // No key is in two lists.
        let all: Vec<u32> = [
            &PISTOLS[..],
            &REVOLVERS,
            &SMGS,
            &SHOTGUNS,
            &ASSAULT,
            &TACTICAL,
            &SNIPERS,
            &MACHINE_GUNS,
            &LAUNCHERS,
            &THROWN,
            &SPECIAL,
            &MELEE,
        ]
        .concat();
        let mut unique = all.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), all.len());
        assert_eq!(all.len(), 96);
    }
}
