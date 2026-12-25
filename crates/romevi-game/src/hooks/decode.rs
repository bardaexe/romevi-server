// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reading what a hooked call was given: the damage, the explosion, the fire, the projectile, the
//! shot. Every read goes through [`Memory`], the runtime's guarded read in the game and a byte
//! buffer in tests, so a bad pointer gives `None`, never a fault.

use super::sites::field;
use crate::image::Image;
use crate::pools::{
    GENERATION, GENERATION_SHIFT, HANDLE_GENERATION, KIND_MASK, KIND_SHIFT, NOBODY, SLOT_MASK,
    TAG_BITS,
};

/// Guarded reads of the game's memory.
pub trait Memory {
    /// Fill `out` from `address`; false when any byte is not readable.
    fn read_into(&self, address: u64, out: &mut [u8]) -> bool;

    fn bytes<const N: usize>(&self, address: u64) -> Option<[u8; N]> {
        let mut out = [0u8; N];
        self.read_into(address, &mut out).then_some(out)
    }
    fn u8(&self, address: u64) -> Option<u8> {
        self.bytes::<1>(address).map(|b| b[0])
    }
    fn u32(&self, address: u64) -> Option<u32> {
        self.bytes(address).map(u32::from_le_bytes)
    }
    fn u64(&self, address: u64) -> Option<u64> {
        self.bytes(address).map(u64::from_le_bytes)
    }
    fn f32(&self, address: u64) -> Option<f32> {
        self.bytes(address).map(f32::from_le_bytes)
    }
    fn vec3(&self, address: u64) -> Option<[f32; 3]> {
        Some([
            self.f32(address)?,
            self.f32(address + 4)?,
            self.f32(address + 8)?,
        ])
    }
}

impl Memory for Image {
    fn read_into(&self, address: u64, out: &mut [u8]) -> bool {
        Image::read_into(self, address, out)
    }
}

/// What kind of entity a pointer is, by the type byte at +0x30.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityKind {
    Vehicle,
    Ped,
    Object,
    Other(u8),
}

impl EntityKind {
    pub fn from_byte(byte: u8) -> Self {
        match byte {
            2 => Self::Vehicle,
            3 => Self::Ped,
            4 => Self::Object,
            other => Self::Other(other),
        }
    }
}

/// An entity the game passed: its address and kind. Address 0 is "none".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entity {
    pub address: u64,
    pub kind: Option<EntityKind>,
}

impl Entity {
    pub const NONE: Entity = Entity {
        address: 0,
        kind: None,
    };

    pub fn read(memory: &impl Memory, address: u64) -> Entity {
        if address == 0 {
            return Self::NONE;
        }
        Entity {
            address,
            kind: memory
                .u8(address + field::entity::KIND)
                .map(EntityKind::from_byte),
        }
    }
}

/// The pool handle of an entity, as the game writes it into damage and projectiles:
/// bits 0-16 the slot, 17-21 the entity type, 22-31 the slot's generation. `pools` is the address
/// of the pool table ([`super::sites::POOLS`] in the game).
pub fn handle_of(memory: &impl Memory, pools: u64, entity: u64) -> Option<u32> {
    let kind = memory.u8(entity + field::entity::KIND)?;
    let pool = memory.u64(pools + u64::from(kind) * 8)?;
    let base = memory.u64(pool)?;
    let stride = u64::from(memory.u32(pool + field::pool::STRIDE)?);
    if stride == 0 || entity < base {
        return None;
    }
    let slot = (((entity - base) / stride) & u64::from(SLOT_MASK)) as u32;
    let generations = memory.u64(pool + field::pool::WORDS)?;
    let generation = memory.u32(generations + u64::from(slot) * 4)?;
    Some(
        u32::from(kind & KIND_MASK as u8) << KIND_SHIFT
            | slot
            | (generation & GENERATION) << GENERATION_SHIFT,
    )
}

/// The entity a pool handle names, if its slot still holds that generation.
pub fn entity_of(memory: &impl Memory, pools: u64, handle: u32) -> Option<u64> {
    if handle == 0 || handle & SLOT_MASK == NOBODY {
        return None;
    }
    let kind = (handle >> KIND_SHIFT) & KIND_MASK;
    let slot = handle & SLOT_MASK;
    let pool = memory.u64(pools + u64::from(kind) * 8)?;
    let base = memory.u64(pool)?;
    let stride = u64::from(memory.u32(pool + field::pool::STRIDE)?);
    let generations = memory.u64(pool + field::pool::WORDS)?;
    let generation = memory.u32(generations + u64::from(slot) * 4)?;
    ((generation & GENERATION) << GENERATION_SHIFT == handle & HANDLE_GENERATION)
        .then_some(base + u64::from(slot) * stride)
}

/// The bone tag a component reference names (the game's own lookup, `+0x302820`, which
/// `GET_PED_LAST_DAMAGE_BONE` uses), or `None` when it names nothing this can follow. `level` is
/// the address of the slot holding the physics level ([`super::sites::PHYSICS_LEVEL`] in the
/// game).
///
/// The game: the instance is the level's entry for the handle's slot, if its generation matches;
/// an instance of kind 2, 3 or 11 to 16 whose own handle is the reference's maps the component
/// through its type: the child's bone index, then that bone's tag. (Other kinds take another
/// path, through a table this does not follow.)
pub fn bone_of(memory: &impl Memory, level: u64, component: u64) -> Option<u32> {
    let handle = component as u32;
    let child = (component >> 32) as u16;
    if handle == 0
        || child == field::component::NO_COMPONENT
        || child == field::component::REFUSED_COMPONENT
    {
        return None;
    }
    let instances = memory.u64(memory.u64(level)? + field::component::LEVEL_INSTANCES)?;
    let entry = instances
        + u64::from(handle & field::component::LEVEL_SLOT_MASK) * field::component::ENTRY_STRIDE;
    let generation = memory.bytes::<2>(entry + field::component::ENTRY_GENERATION)?;
    if u16::from_le_bytes(generation) != (handle >> field::component::LEVEL_GENERATION_SHIFT) as u16
    {
        return None;
    }
    let instance = memory.u64(entry)?;
    if instance == 0 || memory.u32(instance + field::component::INSTANCE_HANDLE)? != handle {
        return None;
    }
    let kind = memory.u8(instance + field::component::INSTANCE_KIND)?;
    if kind & !1 != field::component::BONED_KIND_PAIR
        && !field::component::BONED_KINDS.contains(&kind)
    {
        return None;
    }
    let kind_of = memory.u64(instance + field::component::INSTANCE_TYPE)?;
    let children = memory.u64(kind_of + field::component::TYPE_CHILDREN)?;
    let bone = memory.bytes::<2>(
        children + u64::from(child) * field::component::CHILD_STRIDE + field::component::CHILD_BONE,
    )?;
    let bone = i16::from_le_bytes(bone);
    if bone < 0 {
        return None;
    }
    let bones = memory.u64(kind_of + field::component::TYPE_BONES)?;
    let tag = memory
        .u32(bones + bone as u64 * field::component::BONE_STRIDE + field::component::BONE_TAG)?;
    (tag != 0).then_some(tag)
}

/// One damage, as `DamageInfo::Compute` received it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Damage {
    /// The `DamageInfo` and the caller's response, for writing a decision back.
    pub info: u64,
    pub response: u64,
    pub victim: Entity,
    /// The inflictor's pool handle (0x1FFFF in the slot bits: none) and the entity it names now.
    pub inflictor_handle: u32,
    pub inflictor: Entity,
    pub weapon: u32,
    /// The body part hit, the game's own component reference.
    pub component: u64,
    /// The bone tag that reference names ([`bone_of`]), read while the damage is under way.
    pub bone: Option<u32>,
    pub amount: f32,
    pub flags: u64,
}

impl Damage {
    /// `pools`: the pool table's address, to name the inflictor; `level`: the physics level's
    /// slot, to name the bone hit.
    pub fn read(
        memory: &impl Memory,
        (pools, level): (u64, u64),
        info: u64,
        response: u64,
    ) -> Option<Damage> {
        let inflictor_handle = memory.u32(info + field::damage::INFLICTOR)?;
        let inflictor = entity_of(memory, pools, inflictor_handle)
            .map(|a| Entity::read(memory, a))
            .unwrap_or(Entity::NONE);
        let component = memory.u64(info + field::damage::COMPONENT)?;
        Some(Damage {
            info,
            response,
            victim: Entity::read(memory, memory.u64(info + field::damage::VICTIM)?),
            inflictor_handle,
            inflictor,
            weapon: memory.u32(info + field::damage::WEAPON)?,
            component,
            bone: bone_of(memory, level, component),
            amount: memory.f32(info + field::damage::AMOUNT)?,
            flags: memory.u64(info + field::damage::FLAGS)?,
        })
    }
}

/// One explosion request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Explosion {
    pub args: u64,
    /// The explosion type (the script natives' `explosionType`).
    pub kind: u32,
    pub position: [f32; 3],
    /// What exploded (a vehicle, a projectile's entity) and who is blamed.
    pub source: u64,
    pub owner: u64,
    pub damage_scale: f32,
    pub camera_shake: f32,
    pub audible: bool,
    pub invisible: bool,
    /// The projectile that detonated, when it came from one (`CreateExplosion`'s second argument).
    pub projectile: u64,
}

impl Explosion {
    pub fn read(memory: &impl Memory, args: u64, projectile: u64) -> Option<Explosion> {
        Some(Explosion {
            args,
            kind: memory.u32(args + field::explosion::KIND)?,
            position: memory.vec3(args + field::explosion::POSITION)?,
            source: memory.u64(args + field::explosion::SOURCE)?,
            owner: memory.u64(args + field::explosion::OWNER)?,
            damage_scale: memory.f32(args + field::explosion::DAMAGE_SCALE)?,
            camera_shake: memory.f32(args + field::explosion::CAMERA_SHAKE)?,
            audible: memory.u8(args + field::explosion::AUDIBLE)? != 0,
            invisible: memory.u8(args + field::explosion::INVISIBLE)? != 0,
            projectile,
        })
    }
}

/// What a fire is started on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FireTarget {
    World,
    Ped,
    Vehicle,
    Object,
}

/// One fire about to be created.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fire {
    pub params: u64,
    pub target: FireTarget,
    /// The burning entity (0 for a fire in the world).
    pub entity: u64,
    /// Where a fire in the world starts.
    pub position: Option<[f32; 3]>,
}

impl Fire {
    pub fn read(memory: &impl Memory, target: FireTarget, params: u64) -> Option<Fire> {
        let (entity, position) = match target {
            FireTarget::World => (0, Some(memory.vec3(params + field::fire::WORLD_POSITION)?)),
            FireTarget::Ped => (memory.u64(params + field::fire::PED_ENTITY)?, None),
            FireTarget::Vehicle => (memory.u64(params + field::fire::VEHICLE_ENTITY)?, None),
            FireTarget::Object => (memory.u64(params + field::fire::OBJECT_ENTITY)?, None),
        };
        Some(Fire {
            params,
            target,
            entity,
            position,
        })
    }
}

/// A projectile being set up: its entity, who launched it and with what.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Projectile {
    pub component: u64,
    pub entity: u64,
    pub owner: u64,
    pub weapon: u32,
}

impl Projectile {
    /// From the call's registers: the component in `rcx`, the weapon in `r8d`, the owner the fifth
    /// argument (`stack_args[0]`, the slot at return address + 0x28).
    pub fn read(memory: &impl Memory, rcx: u64, r8: u64, owner: u64) -> Option<Projectile> {
        Some(Projectile {
            component: rcx,
            entity: memory.u64(rcx + field::projectile::ENTITY)? & !TAG_BITS,
            owner,
            weapon: r8 as u32,
        })
    }
}

/// A weapon firing once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub weapon: u64,
    pub shooter: u64,
    pub muzzle: Option<[f32; 3]>,
    pub end: Option<[f32; 3]>,
}

impl Shot {
    pub fn read(memory: &impl Memory, weapon: u64, params: u64) -> Option<Shot> {
        Some(Shot {
            weapon,
            shooter: memory.u64(params + field::shot::SHOOTER)?,
            muzzle: memory.vec3(params + field::shot::MUZZLE),
            end: memory.vec3(params + field::shot::END),
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::hooks::sites::{PHYSICS_LEVEL, POOLS};

    /// Memory made of byte blocks at chosen addresses.
    #[derive(Default)]
    pub(crate) struct Blocks(pub Vec<(u64, Vec<u8>)>);

    impl Blocks {
        pub(crate) fn put(&mut self, address: u64, bytes: &[u8]) {
            for (base, data) in &mut self.0 {
                if address >= *base && address + bytes.len() as u64 <= *base + data.len() as u64 {
                    let at = (address - *base) as usize;
                    data[at..at + bytes.len()].copy_from_slice(bytes);
                    return;
                }
            }
            panic!("no block holds {address:#x}");
        }
        pub(crate) fn block(&mut self, address: u64, length: usize) {
            self.0.push((address, vec![0; length]));
        }
    }

    impl Memory for Blocks {
        fn read_into(&self, address: u64, out: &mut [u8]) -> bool {
            self.0.iter().any(|(base, data)| {
                let end = *base + data.len() as u64;
                if address >= *base && address + out.len() as u64 <= end {
                    let at = (address - *base) as usize;
                    out.copy_from_slice(&data[at..at + out.len()]);
                    true
                } else {
                    false
                }
            })
        }
    }

    const PED_POOL: u64 = 0x5000;
    const PEDS: u64 = 0x10_0000;
    const GENERATIONS: u64 = 0x6000;
    pub(crate) const STRIDE: u64 = 0x400;

    /// A ped pool of 4 slots (stride 0x400) with generations 1..=4, and its entities typed as peds.
    pub(crate) fn peds() -> Blocks {
        let mut m = Blocks::default();
        m.block(POOLS, 8 * 8);
        m.block(PED_POOL, 0x30);
        m.block(GENERATIONS, 16);
        m.block(PEDS, 4 * STRIDE as usize);
        m.put(POOLS + 3 * 8, &PED_POOL.to_le_bytes());
        m.put(PED_POOL, &PEDS.to_le_bytes());
        m.put(PED_POOL + 8, &(STRIDE as u32).to_le_bytes());
        m.put(PED_POOL + 0x28, &GENERATIONS.to_le_bytes());
        for slot in 0..4u64 {
            m.put(
                GENERATIONS + slot * 4,
                &(((slot as u32) + 1) << 17).to_le_bytes(),
            );
            m.put(PEDS + slot * STRIDE + 0x30, &[3]);
        }
        m
    }

    pub(crate) fn ped(slot: u64) -> u64 {
        PEDS + slot * STRIDE
    }

    #[test]
    fn handles_round_trip_and_reject_a_stale_generation() {
        let mut m = peds();
        let h = handle_of(&m, POOLS, ped(2)).unwrap();
        // type 3 at bit 17, slot 2, generation 3 at bit 22
        assert_eq!(h, 3 << 17 | 2 | 3 << 22);
        assert_eq!(entity_of(&m, POOLS, h), Some(ped(2)));
        // The slot is reused: the old handle names nothing.
        m.put(GENERATIONS + 8, &(9u32 << 17).to_le_bytes());
        assert_eq!(entity_of(&m, POOLS, h), None);
        assert_eq!(entity_of(&m, POOLS, 0x1_FFFF | 3 << 17), None);
        assert_eq!(handle_of(&m, POOLS, 0xDEAD_0000), None);
    }

    #[test]
    fn decodes_a_damage_info() {
        let mut m = peds();
        let info = 0x20_0000;
        let response = 0x21_0000;
        m.block(info, 0x100);
        m.block(response, 0x50);
        let shooter = handle_of(&m, POOLS, ped(1)).unwrap();
        m.put(info + 0x10, &7u64.to_le_bytes());
        m.put(info + 0x20, &ped(3).to_le_bytes());
        m.put(info + 0x60, &shooter.to_le_bytes());
        m.put(info + 0x68, &0xABCDu64.to_le_bytes());
        m.put(info + 0x70, &25.5f32.to_le_bytes());
        m.put(info + 0x7C, &0x1B06_D571u32.to_le_bytes());
        let d = Damage::read(&m, (POOLS, PHYSICS_LEVEL), info, response).unwrap();
        assert_eq!(d.victim.address, ped(3));
        assert_eq!(d.victim.kind, Some(EntityKind::Ped));
        assert_eq!(d.inflictor.address, ped(1));
        assert_eq!(d.inflictor_handle, shooter);
        assert_eq!(d.weapon, 0x1B06_D571);
        assert_eq!(d.component, 0xABCD);
        assert_eq!(d.bone, None, "a reference with no instance names no bone");
        assert_eq!(d.amount, 25.5);
        assert_eq!(d.flags, 7);
        // No inflictor.
        m.put(info + 0x60, &0x1_FFFFu32.to_le_bytes());
        assert_eq!(
            Damage::read(&m, (POOLS, PHYSICS_LEVEL), info, response)
                .unwrap()
                .inflictor,
            Entity::NONE
        );
        // An unreadable info decodes to nothing.
        assert_eq!(
            Damage::read(&m, (POOLS, PHYSICS_LEVEL), 0x9999_0000, response),
            None
        );
        // The body part hit, through the physics level: the head.
        level(&mut m);
        m.put(info + 0x68, &HEAD_REFERENCE.to_le_bytes());
        let d = Damage::read(&m, (POOLS, PHYSICS_LEVEL), info, response).unwrap();
        assert_eq!(d.bone, Some(SKEL_HEAD));
    }

    const INSTANCES: u64 = 0x7100;
    const INSTANCE: u64 = 0x7800;
    const KIND: u64 = 0x8000;
    const CHILDREN: u64 = 0xA000;
    const BONES: u64 = 0x9000;
    const SKEL_HEAD: u32 = 0x34C5_3E77;
    /// Slot 5, generation 0x42, child 2: the instance below, whose child 2 is bone 7, the head.
    const HEAD_REFERENCE: u64 = 0xFFFF_0002_0042_0005;

    /// A physics level with one ped instance (kind 3) in slot 5, generation 0x42, whose type
    /// binds child 2 to bone 7, tagged `SKEL_Head`.
    fn level(m: &mut Blocks) {
        m.block(PHYSICS_LEVEL, 8);
        m.block(0x7000, 0x30);
        m.block(INSTANCES, 16 * 8);
        m.block(INSTANCE, 0x200);
        m.block(KIND, 0x30);
        m.block(CHILDREN, 4 * 0x50);
        m.block(BONES, 8 * 0x70);
        m.put(PHYSICS_LEVEL, &0x7000u64.to_le_bytes());
        m.put(0x7000 + 0x28, &INSTANCES.to_le_bytes());
        m.put(INSTANCES + 5 * 16, &INSTANCE.to_le_bytes());
        m.put(INSTANCES + 5 * 16 + 8, &0x42u16.to_le_bytes());
        m.put(INSTANCE + 0x10, &0x0042_0005u32.to_le_bytes());
        m.put(INSTANCE + 0x155, &[3]);
        m.put(INSTANCE + 0x1A8, &KIND.to_le_bytes());
        m.put(KIND + 0x20, &BONES.to_le_bytes());
        m.put(KIND + 0x28, &CHILDREN.to_le_bytes());
        for child in 0..4u64 {
            m.put(CHILDREN + child * 0x50 + 0x48, &(-1i16).to_le_bytes());
        }
        m.put(CHILDREN + 2 * 0x50 + 0x48, &7i16.to_le_bytes());
        m.put(BONES + 7 * 0x70 + 8, &SKEL_HEAD.to_le_bytes());
    }

    #[test]
    fn a_component_reference_names_its_bone_the_game_s_way() {
        let mut m = peds();
        level(&mut m);
        assert_eq!(bone_of(&m, PHYSICS_LEVEL, HEAD_REFERENCE), Some(SKEL_HEAD));
        // The bits above the component do not matter.
        assert_eq!(
            bone_of(&m, PHYSICS_LEVEL, HEAD_REFERENCE & 0xFFFF_FFFF_FFFF),
            Some(SKEL_HEAD)
        );
        // None: the record's "nothing", no component, the special kind, a stale generation,
        // another slot, and a child bound to no bone.
        for reference in [
            0xFFFF_FFFF_0000_0000,
            0xFFFF_FFFF_0042_0005,
            0xFFFF_FFFE_0042_0005,
            0xFFFF_0002_0043_0005,
            0xFFFF_0002_0042_0006,
            0xFFFF_0001_0042_0005,
        ] {
            assert_eq!(
                bone_of(&m, PHYSICS_LEVEL, reference),
                None,
                "{reference:#x}"
            );
        }
        // The kinds the game maps through the type: 2, 3 and 11 to 16; not others.
        for (kind, named) in [(2, true), (12, true), (16, true), (4, false), (17, false)] {
            m.put(INSTANCE + 0x155, &[kind]);
            assert_eq!(
                bone_of(&m, PHYSICS_LEVEL, HEAD_REFERENCE).is_some(),
                named,
                "kind {kind}"
            );
        }
        m.put(INSTANCE + 0x155, &[3]);
        // An instance that is not the one the handle names.
        m.put(INSTANCE + 0x10, &0x0041_0005u32.to_le_bytes());
        assert_eq!(bone_of(&m, PHYSICS_LEVEL, HEAD_REFERENCE), None);
        // No level at all.
        assert_eq!(bone_of(&peds(), PHYSICS_LEVEL, HEAD_REFERENCE), None);
    }

    #[test]
    fn decodes_explosion_args_fires_projectiles_and_shots() {
        let mut m = peds();
        let args = 0x30_0000;
        m.block(args, 0x140);
        m.put(args, &2u32.to_le_bytes());
        for (i, v) in [1.0f32, 2.0, 3.0].iter().enumerate() {
            m.put(args + 0x10 + 4 * i as u64, &v.to_le_bytes());
        }
        m.put(args + 0x28, &ped(0).to_le_bytes());
        m.put(args + 0x3C, &1.5f32.to_le_bytes());
        m.put(args + 0x54, &[1, 0]);
        let e = Explosion::read(&m, args, 0x77).unwrap();
        assert_eq!(
            (
                e.kind,
                e.position,
                e.owner,
                e.damage_scale,
                e.audible,
                e.invisible
            ),
            (2, [1.0, 2.0, 3.0], ped(0), 1.5, true, false)
        );
        assert_eq!(e.projectile, 0x77);

        let params = 0x40_0000;
        m.block(params, 0x130);
        m.put(params + 0x40, &ped(2).to_le_bytes());
        let f = Fire::read(&m, FireTarget::Ped, params).unwrap();
        assert_eq!((f.entity, f.position), (ped(2), None));
        let w = Fire::read(&m, FireTarget::World, args + 0x10).unwrap();
        assert_eq!(w.position, Some([1.0, 2.0, 3.0]));

        m.put(params + 8, &(ped(1) | 0x5).to_le_bytes());
        let p = Projectile::read(&m, params, 0xFFFF_FFFF_A284_510B, ped(0)).unwrap();
        assert_eq!((p.entity, p.owner, p.weapon), (ped(1), ped(0), 0xA284_510B));

        m.put(params + 0x50, &ped(0).to_le_bytes());
        // Pointers of whoever asked for the shot, long gone.
        m.put(params + 0x70, &0x66_0000u64.to_le_bytes());
        m.put(params + 0x78, &0x66_0010u64.to_le_bytes());
        for (i, v) in [1.0f32, 2.0, 3.0, 1.0, 4.0, 5.0, 6.0].iter().enumerate() {
            m.put(params + 0x110 + 4 * i as u64, &v.to_le_bytes());
        }
        let s = Shot::read(&m, 0x1234, params).unwrap();
        assert_eq!(
            (s.shooter, s.muzzle, s.end),
            (ped(0), Some([1.0, 2.0, 3.0]), Some([4.0, 5.0, 6.0]))
        );
    }
}
