// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the game damages, explodes, burns and shoots: the functions and every direct call to them
//! in the supported build. Offsets from the image base; `docs/design/GAME-HOOKS.md` gives the
//! evidence for each.
//!
//! Every site listed is a 5-byte `call rel32` (`E8`) to its target; the runtime checks that before
//! patching and refuses otherwise. Sites that reach a target by a tail jump (`E9`) cannot be
//! replaced and are listed in the notes of the target they reach instead.

/// A function the hooks reach, and the direct calls to it that they patch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub name: &'static str,
    pub offset: u64,
    pub sites: &'static [u64],
}

/// `DamageInfo::Compute(info, response) -> bool`: every damage the game applies passes through it
/// (from `DamageApply`, `+0x1F9ED70`, and two more paths, one of them a tail jump). Hooked at its
/// entry, so no caller is missed.
pub const DAMAGE: u64 = 0x172_B5C0;
/// Its first bytes: eight pushes, whole instructions, position independent.
pub const DAMAGE_PROLOGUE: [u8; 12] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
];

/// `AddExplosion(args, u8, u32)`: queues an explosion request (8 slots) for the explosion manager,
/// or creates it at once when the queue is full (a tail jump to [`EXPLOSION_CREATE`]). The return
/// value is unused at every site below.
pub const EXPLOSION_REQUEST: Target = Target {
    name: "explosion request",
    offset: 0x1C5_81A0,
    sites: &[
        0x115_928D, 0x120_78D3, 0x189_7038, 0x18C_F453, 0x251_C6C9, 0x251_C951, 0x251_D08D,
        0x2B8_83C9, 0x2B8_8BD0, 0x335_F03A, 0x339_0E3E, 0x3AF_D665, 0x3C3_86DE, 0x3C3_8A63,
        0x411_C375, 0x411_C7C2, 0x411_D2C4, 0x464_78ED, 0x49E_BCBF, 0x4BB_8202, 0x593_BE83,
    ],
};

/// `CreateExplosion(args, projectile, force) -> bool`. The direct calls that do not come from a
/// queued request: projectiles detonating (`+0x3B03343`) and three others. The job that runs queued
/// requests (`+0x2518FC2`) and the full-queue tail jump (`+0x1C5846F`) are left alone, so each
/// explosion is seen once, at its request.
pub const EXPLOSION_CREATE: Target = Target {
    name: "explosion create",
    offset: 0x251_8FE0,
    sites: &[0x254_5699, 0x3AF_2150, 0x3B0_3343, 0x3C0_0805],
};

/// The four fire creators: one parameter block in, the new fire out (0 when none was made).
pub const FIRE_WORLD: Target = Target {
    name: "fire (world)",
    offset: 0x5AF_A990,
    sites: &[
        0x0B6_ADCF, 0x10C_E817, 0x10C_E848, 0x197_DB2B, 0x251_D571, 0x3A1_2066,
    ],
};
pub const FIRE_PED: Target = Target {
    name: "fire (ped)",
    offset: 0x3A1_0980,
    sites: &[
        0x140_1F70, 0x140_2268, 0x1A6_B1E7, 0x1A6_B619, 0x251_CDF5, 0x3A1_1FC6, 0x3A1_2C49,
        0x466_80A4, 0x5E6_BEB6,
    ],
};
pub const FIRE_VEHICLE: Target = Target {
    name: "fire (vehicle)",
    offset: 0x0B6_F7E0,
    sites: &[0x0B6_D201, 0x176_42B0, 0x197_D7A4, 0x252_1045, 0x3A1_20F3],
};
pub const FIRE_OBJECT: Target = Target {
    name: "fire (object)",
    offset: 0x176_7760,
    sites: &[
        0x176_5A73, 0x197_DE88, 0x250_4A75, 0x251_DC4E, 0x2FC_CB1D, 0x3A1_1EFD,
    ],
};
pub const FIRES: [Target; 4] = [FIRE_WORLD, FIRE_PED, FIRE_VEHICLE, FIRE_OBJECT];

/// Projectile set-up: owner, weapon and fuse written into a new projectile's component. Observed
/// only (a call-site before-hook), never blocked.
pub const PROJECTILE: Target = Target {
    name: "projectile set-up",
    offset: 0x3B0_1160,
    sites: &[0x252_402D, 0x252_69A8, 0x2C3_743E],
};

/// A weapon firing once (guns, and the script natives that shoot), by the prepared parameters
/// (`+0xE0A370` makes them): `(weapon, prepared, _, kind)`. Its two callers are `CWeapon::Fire`
/// (`+0xE0A0A0`, itself called from 18 places), and the work queued for a shot prepared earlier
/// (`+0x25261C0`), which never goes through `CWeapon::Fire`; a pistol on foot was only seen to take
/// the first. Observed only.
pub const SHOT: Target = Target {
    name: "weapon fire",
    offset: 0x0E0_A130,
    sites: &[0x0E0_A0D1, 0x252_62F5],
};

/// Every call-site target, for checks.
pub const ALL: [Target; 8] = [
    EXPLOSION_REQUEST,
    EXPLOSION_CREATE,
    FIRE_WORLD,
    FIRE_PED,
    FIRE_VEHICLE,
    FIRE_OBJECT,
    PROJECTILE,
    SHOT,
];

/// `EntityFromScriptValue(&value) -> entity`: the 16-byte entity value natives take and give, to
/// the entity's address (0: none). `GET_ENTITY_HEALTH` resolves its argument with it.
pub const ENTITY_FROM_VALUE: u64 = 0x7B_A630;

/// A vehicle's script value, made if it has none: `fn(vehicle, out: *mut [u64; 2], mode)`, mode
/// 2 to make one (`GET_CLOSEST_VEHICLE`'s worker, `+0x4AB3878`).
pub const VEHICLE_VALUE: u64 = 0x1FB_BAC0;
/// A ped's, the same way (`GET_PED_IN_VEHICLE_SEAT`'s worker ends in a tail jump to it).
pub const PED_VALUE: u64 = 0x2A_6520;
/// An object's, the same way: the same function as a ped's (`GET_CLOSEST_OBJECT_OF_TYPE`'s
/// worker calls `+0x2A6520(object, out, 2)` at `+0x4C200F2`).
pub const OBJECT_VALUE: u64 = 0x2A_6520;

/// The pool table: one pointer per entity type, to `{ base, stride: u32, .., generations @ +0x28 }`.
pub const POOLS: u64 = 0xABB_E7C0;

/// The slot holding the ped pool (the same kind of pool as [`POOLS`]' own):
/// `_GET_NUM_FREE_SLOTS_IN_PED_POOL` (`+0x4E4BC50`) reads its capacity and count from it, and the
/// seat reader (`+0x4DB6390`) resolves a seat's ped through it.
pub const PED_POOL: u64 = 0xABB_6918;

/// The component table: 0x238 bytes per entity type. `+0x4EB3780(handle)` finds an entity's seat
/// component through it (`crate::pools::seat_component`).
pub const COMPONENTS: u64 = 0xABB_F3B0;

/// The slot holding the physics level: its instance table, at `+0x28`, has 16-byte entries
/// `{ instance, generation: u16 @ +8 }`. The game's component-to-bone lookup (`+0x302820`, behind
/// `GET_PED_LAST_DAMAGE_BONE`) finds a component reference's instance through it.
pub const PHYSICS_LEVEL: u64 = 0xABB_F348;

/// The pools whose handles natives take as plain numbers (`crate::script_pools`): the slot
/// holding each pool's pointer, and the slot size its creator gives the pool constructor
/// (`+0x1895E90(pool, capacity, slotSize)`, which stores the size at `+0x08`). Each creator asks
/// the configuration map (`+0x50CEF40`) for the capacity by the name hash noted.
pub mod script_pools {
    /// The shared script handle pool (volumes, item sets, prompts, interactions and more): its
    /// lookup `+0x8BC570` loads the pointer at `+0x8BC578`; made by `+0x5C8FE20` (name hash
    /// 0x7311A8D7).
    pub const HANDLES: u64 = 0x98F_84A0;
    pub const HANDLES_SLOT: u32 = 0x20;
    /// Script instances: `+0x188FFCA` loads the pointer; made by `+0x5CED560` (0xD7455258).
    pub const INSTANCES: u64 = 0xA92_2EC8;
    pub const INSTANCES_SLOT: u32 = 0x60;
    /// Interiors: `SET_INTERIOR_ACTIVE`'s lookup loads the pointer at `+0x3E936ED`; made by
    /// `+0x5AD81C0` (0x529485A1).
    pub const INTERIORS: u64 = 0x9E5_76C8;
    pub const INTERIORS_SLOT: u32 = 0x150;
    /// Localized texts: `+0x37597A0` loads the pointer; made by `+0x5B403B0` (0x559D2541).
    pub const TEXTS: u64 = 0x8FD_CA48;
    pub const TEXTS_SLOT: u32 = 0x30;
}

/// Fields of the structures the hooks read, as offsets into them.
pub mod field {
    /// `DamageInfo`.
    pub mod damage {
        pub const FLAGS: u64 = 0x10;
        pub const VICTIM: u64 = 0x20;
        /// Bit 0: cancelled. The consequences (`+0x1C06840`) and `+0x161DAD0` return at once.
        pub const STATE: u64 = 0x58;
        /// The inflictor as a pool handle.
        pub const INFLICTOR: u64 = 0x60;
        /// The body part hit, as a component reference ([`super::component`]).
        pub const COMPONENT: u64 = 0x68;
        pub const AMOUNT: u64 = 0x70;
        pub const WEAPON: u64 = 0x7C;
    }
    /// The damage response the caller passes. Bit 0 of the byte at 8 set on entry makes `Compute`
    /// cancel the damage and return false; the game clears the byte itself otherwise.
    pub mod response {
        pub const FLAGS: u64 = 0x08;
    }
    /// `ExplosionArgs` (0x140 bytes).
    pub mod explosion {
        pub const KIND: u64 = 0x00;
        pub const POSITION: u64 = 0x10;
        pub const SOURCE: u64 = 0x20;
        pub const OWNER: u64 = 0x28;
        pub const DAMAGE_SCALE: u64 = 0x3C;
        pub const CAMERA_SHAKE: u64 = 0x48;
        pub const AUDIBLE: u64 = 0x54;
        pub const INVISIBLE: u64 = 0x55;
    }
    /// The fire creators' parameter blocks: where the burning entity is.
    pub mod fire {
        pub const WORLD_POSITION: u64 = 0x00;
        pub const PED_ENTITY: u64 = 0x40;
        pub const VEHICLE_ENTITY: u64 = 0x50;
        pub const OBJECT_ENTITY: u64 = 0x50;
    }
    /// The prepared parameters of a shot. The muzzle and the end are in them; the pointers at
    /// `+0x70` and `+0x78` are left from who asked for the shot, and may point nowhere by now.
    pub mod shot {
        pub const SHOOTER: u64 = 0x50;
        pub const MUZZLE: u64 = 0x110;
        pub const END: u64 = 0x120;
    }
    /// A component reference (8 bytes, written by `+0x4E25B10`): the physics instance's level
    /// handle in the low 32 bits (slot in bits 0-15, generation in bits 16-31), the component
    /// in bits 32-47 (`0xFFFF` none, `0xFFFE` a special kind the bone lookup refuses), `0xFFFF`
    /// above. None is `0xFFFFFFFF_00000000`.
    pub mod component {
        /// The physics level's instance table, and its entries.
        pub const LEVEL_INSTANCES: u64 = 0x28;
        pub const ENTRY_STRIDE: u64 = 0x10;
        pub const ENTRY_GENERATION: u64 = 0x08;
        /// The instance: its own level handle, its kind, and its type (archetype).
        pub const INSTANCE_HANDLE: u64 = 0x10;
        pub const INSTANCE_KIND: u64 = 0x155;
        pub const INSTANCE_TYPE: u64 = 0x1A8;
        /// A type's bones (`0x70` each, the tag at `+8`) and its physics children (`0x50` each,
        /// the child's bone index, an i16, at `+0x48`).
        pub const TYPE_BONES: u64 = 0x20;
        pub const TYPE_CHILDREN: u64 = 0x28;
        pub const BONE_STRIDE: u64 = 0x70;
        pub const BONE_TAG: u64 = 0x08;
        pub const CHILD_STRIDE: u64 = 0x50;
        pub const CHILD_BONE: u64 = 0x48;
        /// The level handle's slot (bits 0-15) and where its generation starts.
        pub const LEVEL_SLOT_MASK: u32 = 0xFFFF;
        pub const LEVEL_GENERATION_SHIFT: u32 = 16;
        /// The component bits: none, and the special kind the bone lookup refuses.
        pub const NO_COMPONENT: u16 = 0xFFFF;
        pub const REFUSED_COMPONENT: u16 = 0xFFFE;
        /// The instance kinds the bone lookup follows: 2 and 3 (the low bit left out), and
        /// 11 to 16.
        pub const BONED_KIND_PAIR: u8 = 2;
        pub const BONED_KINDS: std::ops::Range<u8> = 11..17;
    }
    /// A pool's header (`sites::POOLS` holds a pointer to one per entity type): the slot size
    /// (u32), and the pointer to a word per slot whose bits 17 to 26 are its generation.
    pub mod pool {
        pub const STRIDE: u64 = 0x08;
        pub const WORDS: u64 = 0x28;
    }
    /// The component `CProjectile`'s setup is given: its entity, the low four bits tags.
    pub mod projectile {
        pub const ENTITY: u64 = 0x08;
    }
    /// Any entity.
    pub mod entity {
        /// 2 vehicle, 3 ped, 4 object.
        pub const KIND: u64 = 0x30;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::MIN_IMAGE_SIZE;

    fn offsets() -> Vec<u64> {
        // The pool table has a pointer for each of the 32 entity types.
        let mut all = vec![
            DAMAGE,
            ENTITY_FROM_VALUE,
            VEHICLE_VALUE,
            PED_VALUE,
            OBJECT_VALUE,
            crate::lock::SCRIPT_LOCK + 0x10,
            crate::lock::ACQUIRE,
            crate::lock::RELEASE,
            POOLS,
            POOLS + 31 * 8,
            PED_POOL,
            COMPONENTS + 31 * 0x238,
            PHYSICS_LEVEL,
            script_pools::HANDLES,
            script_pools::INSTANCES,
            script_pools::INTERIORS,
            script_pools::TEXTS,
        ];
        for target in ALL {
            all.push(target.offset);
            all.extend(target.sites);
        }
        all
    }

    #[test]
    fn every_address_is_inside_the_image() {
        for offset in offsets() {
            assert!(
                offset > 0x1000 && offset + 8 <= MIN_IMAGE_SIZE,
                "{offset:#x}"
            );
        }
    }

    #[test]
    fn sites_are_sorted_unique_and_not_targets() {
        let targets: Vec<u64> = ALL.iter().map(|t| t.offset).chain([DAMAGE]).collect();
        let mut all = Vec::new();
        for target in ALL {
            assert!(!target.sites.is_empty(), "{}", target.name);
            assert!(
                target.sites.windows(2).all(|w| w[0] < w[1]),
                "{}",
                target.name
            );
            for &site in target.sites {
                // A site is a call inside some other function, never a function start here.
                assert!(!targets.contains(&site), "{site:#x}");
                // Nor inside the damage prologue that is rewritten.
                assert!(!(DAMAGE..DAMAGE + 12).contains(&site), "{site:#x}");
                all.push(site);
            }
        }
        all.sort_unstable();
        // Each call is five bytes: no two listed sites overlap (or repeat).
        assert!(all.windows(2).all(|w| w[1] - w[0] >= 5));
    }

    #[test]
    fn site_counts_match_the_study() {
        let counts: Vec<usize> = ALL.iter().map(|t| t.sites.len()).collect();
        assert_eq!(counts, [21, 4, 6, 9, 5, 6, 3, 2]);
        assert_eq!(FIRES.iter().map(|t| t.sites.len()).sum::<usize>(), 26);
    }

    #[test]
    fn the_damage_prologue_is_eight_pushes() {
        // push r15, r14, r13, r12 (REX.B 41 5x), then push rsi, rdi, rbp, rbx (5x).
        assert_eq!(
            &DAMAGE_PROLOGUE[..8],
            &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54]
        );
        assert_eq!(&DAMAGE_PROLOGUE[8..], &[0x56, 0x57, 0x55, 0x53]);
        assert!(DAMAGE_PROLOGUE.len() >= 5 && DAMAGE_PROLOGUE.len() <= 64);
    }
}
