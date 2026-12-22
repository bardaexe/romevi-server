// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared entities' entries in a view and their reports in a sync: bodies, the parts that
//! changed, and the detail.

use super::entity_part;
use super::packed::{Reader, VARINT_BITS, Writer};
use crate::Error;

/// The bytes of an entry's spawn part: its kind and its model.
const SPAWN_BYTES: usize = 1 + 8;
/// The bytes of a position: three `u32`s.
const POSITION_BYTES: usize = 12;
/// The bytes of a rotation: three `i16`s.
const ROTATION_BYTES: usize = 6;
/// The bytes of a velocity: three `i16`s, then a driver's controls, four bytes
/// ([`crate::inputs::PackedInputs`]).
const VELOCITY_BYTES: usize = 6 + 4;
/// The bytes of a status: engine, body and flags, two each, and the doors, one.
const STATUS_BYTES: usize = 7;
/// The bytes of what a simulating game takes up (protocol 31): its parts and its doors, one each.
const TAKE_BYTES: usize = 2;
use crate::entity::{EntityId, PackedBody, PackedEntity};
use crate::inputs::PackedInputs;

pub(super) fn write_body(out: &mut Writer, body: &PackedBody) {
    out.three_u32(body.position);
    out.three_i16(body.rotation);
    out.three_i16(body.velocity);
    out.0.extend_from_slice(&body.inputs.to_bytes());
    out.i16(body.engine);
    out.u16(body.body);
    out.u16(body.flags);
    out.u8(body.doors);
}

pub(super) fn read_body(input: &mut Reader<'_>) -> Result<PackedBody, Error> {
    let body = PackedBody {
        position: input.three_u32()?,
        rotation: input.three_i16()?,
        velocity: input.three_i16()?,
        inputs: PackedInputs::from_bytes(input.take()?),
        engine: input.i16()?,
        body: input.u16()?,
        flags: input.u16()?,
        doors: input.u8()?,
    };
    // Every body must stand for a real state.
    body.unpack()?;
    Ok(body)
}

/// The parts of `entity` that differ from `base`; all of them without one.
pub fn entity_changed(entity: &PackedEntity, base: Option<&PackedEntity>) -> u8 {
    let Some(base) = base else {
        return entity_part::ALL;
    };
    let mut mask = 0;
    for (bit, differs) in [
        (
            entity_part::SPAWN,
            entity.kind != base.kind || entity.model != base.model,
        ),
        (
            entity_part::POSITION,
            entity.body.position != base.body.position,
        ),
        (
            entity_part::ROTATION,
            entity.body.rotation != base.body.rotation,
        ),
        (
            entity_part::VELOCITY,
            entity.body.velocity != base.body.velocity || entity.body.inputs != base.body.inputs,
        ),
        (
            entity_part::STATUS,
            entity.body.engine != base.body.engine
                || entity.body.body != base.body.body
                || entity.body.flags != base.body.flags
                || entity.body.doors != base.body.doors,
        ),
        (
            // What the simulator takes up counts only with a new generation: that it was taken
            // up since is not worth telling.
            entity_part::CONTROL,
            entity.simulator != base.simulator || entity.generation != base.generation,
        ),
        (
            entity_part::DETAIL,
            entity.seats != base.seats || entity.detail != base.detail,
        ),
    ] {
        if differs {
            mask |= bit;
        }
    }
    mask
}

/// Write an entity's entry: removed, or the parts that differ from `base`. Nothing is written
/// for an entity that did not change.
pub(super) fn write_entity(
    out: &mut Writer,
    id: EntityId,
    entity: Option<&PackedEntity>,
    base: Option<&PackedEntity>,
) {
    let Some(entity) = entity else {
        out.varint(u64::from(id.get()));
        out.u8(entity_part::REMOVED);
        return;
    };
    let mask = entity_changed(entity, base);
    if mask == 0 {
        return;
    }
    out.varint(u64::from(id.get()));
    out.u8(mask);
    if mask & entity_part::SPAWN != 0 {
        out.u8(entity.kind);
        out.u64(entity.model);
    }
    if mask & entity_part::POSITION != 0 {
        out.three_u32(entity.body.position);
    }
    if mask & entity_part::ROTATION != 0 {
        out.three_i16(entity.body.rotation);
    }
    if mask & entity_part::VELOCITY != 0 {
        out.three_i16(entity.body.velocity);
        out.0.extend_from_slice(&entity.body.inputs.to_bytes());
    }
    if mask & entity_part::STATUS != 0 {
        out.i16(entity.body.engine);
        out.u16(entity.body.body);
        out.u16(entity.body.flags);
        out.u8(entity.body.doors);
    }
    if mask & entity_part::CONTROL != 0 {
        out.varint(entity.simulator);
        out.varint(u64::from(entity.generation));
        out.u8(entity.take.parts);
        out.u8(entity.take.doors);
    }
    if mask & entity_part::DETAIL != 0 {
        write_detail(out, entity);
    }
}

/// A vehicle's seats and what the server decided of it, or a ped's or an object's detail.
fn write_detail(out: &mut Writer, entity: &PackedEntity) {
    use crate::entity::Detail;
    match &entity.detail {
        Detail::None | Detail::Vehicle(_) => {
            out.u8(entity.seats.len().min(usize::from(u8::MAX)) as u8);
            for (seat, player) in entity.seats.iter().take(usize::from(u8::MAX)) {
                out.u8(*seat as u8);
                out.varint(*player);
            }
            write_vehicle(out, &entity.detail.vehicle_detail());
        }
        Detail::Ped(ped) => {
            out.u32(ped.weapon);
            out.u32(ped.group);
            out.u16(ped.max_health);
            out.u8(ped.flags);
            out.u16(ped.task_number);
            out.u8(ped.task.code());
            write_task(out, &ped.task);
        }
        Detail::Object(object) => {
            out.u8(object.role.code());
            out.u8(object.flags);
            if object.role == crate::entity::Role::Door {
                crate::held_door::write(out, object.door, object.held);
            }
        }
    }
}

/// What the server decided of a vehicle, after its seats: the radio's station, a byte of
/// [`vehicle_part`] bits, then the dirt and the plate when known (protocol 29) and the condition
/// when it is not whole and never repaired (protocol 34).
fn write_vehicle(out: &mut Writer, vehicle: &crate::entity::VehicleDetail) {
    out.u32(vehicle.radio);
    let mut parts = vehicle_part::EMERGENCY * u8::from(vehicle.emergency);
    parts |= vehicle_part::ENGINE_LOCKED * u8::from(vehicle.engine_locked);
    parts |= vehicle_part::FIREPROOF * u8::from(vehicle.fireproof);
    parts |= vehicle_part::FROZEN * u8::from(vehicle.frozen);
    parts |= vehicle_part::INVINCIBLE * u8::from(vehicle.invincible);
    if vehicle.dirt.is_some() {
        parts |= vehicle_part::DIRT;
    }
    if vehicle.plate.is_some() {
        parts |= vehicle_part::PLATE;
    }
    if vehicle.condition != Default::default() {
        parts |= vehicle_part::CONDITION;
    }
    out.u8(parts);
    if let Some(dirt) = vehicle.dirt {
        out.u8(dirt.min(crate::entity::DIRT_STEPS));
    }
    if let Some(plate) = vehicle.plate {
        out.u8(plate.len() as u8);
        out.0.extend_from_slice(plate.as_str().as_bytes());
    }
    if parts & vehicle_part::CONDITION != 0 {
        super::condition::write(out, &vehicle.condition);
    }
}

/// [`write_vehicle`]'s inverse; a dirt, a plate or a condition that is not one is a bad frame.
fn read_vehicle(input: &mut Reader<'_>) -> Result<crate::entity::VehicleDetail, Error> {
    let radio = input.u32()?;
    let parts = input.u8()?;
    let dirt = if parts & vehicle_part::DIRT != 0 {
        let dirt = input.u8()?;
        if dirt > crate::entity::DIRT_STEPS {
            return Err(Error::BadFrame);
        }
        Some(dirt)
    } else {
        None
    };
    let plate = if parts & vehicle_part::PLATE != 0 {
        let length = usize::from(input.u8()?);
        if !(1..=crate::plate::MAX_PLATE).contains(&length) {
            return Err(Error::BadFrame);
        }
        let mut bytes = [0u8; crate::plate::MAX_PLATE];
        for byte in &mut bytes[..length] {
            *byte = input.u8()?;
        }
        let plate = crate::plate::Plate::from_bytes(bytes)?;
        // A NUL inside the length would make a shorter text than was said.
        if plate.len() != length {
            return Err(Error::BadFrame);
        }
        Some(plate)
    } else {
        None
    };
    let condition = super::condition::read(input, parts & vehicle_part::CONDITION != 0)?;
    Ok(crate::entity::VehicleDetail {
        radio,
        emergency: parts & vehicle_part::EMERGENCY != 0,
        engine_locked: parts & vehicle_part::ENGINE_LOCKED != 0,
        fireproof: parts & vehicle_part::FIREPROOF != 0,
        frozen: parts & vehicle_part::FROZEN != 0,
        invincible: parts & vehicle_part::INVINCIBLE != 0,
        dirt,
        plate,
        condition,
    })
}

/// The bits of a vehicle's detail byte (protocol 29): what follows the radio's station.
mod vehicle_part {
    /// It is an emergency vehicle (protocol 27).
    pub const EMERGENCY: u8 = 1 << 0;
    /// The engine is locked.
    pub const ENGINE_LOCKED: u8 = 1 << 1;
    /// A dirt byte follows.
    pub const DIRT: u8 = 1 << 2;
    /// A plate follows: its length (1 to 8), then its bytes.
    pub const PLATE: u8 = 1 << 3;
    /// The broken parts follow (protocol 34, [`super::super::condition`]).
    pub const CONDITION: u8 = 1 << 4;
    /// It is fireproof (protocol 36).
    pub const FIREPROOF: u8 = 1 << 5;
    /// It is held in place (protocol 39).
    pub const FROZEN: u8 = 1 << 6;
    /// It is invincible (protocol 39). Every bit is taken: another needs a second byte.
    pub const INVINCIBLE: u8 = 1 << 7;
}

/// A ped's task's own fields, after its code.
fn write_task(out: &mut Writer, task: &crate::entity::Task) {
    use crate::entity::Task;
    match task {
        Task::Stand | Task::Wander => {}
        Task::GoTo { to, speed } => {
            out.three_u32(*to);
            out.u16(*speed);
        }
        Task::Follow {
            target,
            offset,
            speed,
        } => {
            out.varint(*target);
            out.three_i16(*offset);
            out.u16(*speed);
        }
        Task::EnterVehicle { vehicle, seat } => {
            out.varint(u64::from(vehicle.get()));
            out.u8(*seat as u8);
        }
        Task::LeaveVehicle { vehicle } => out.varint(u64::from(vehicle.get())),
        Task::Animation {
            dictionary,
            name,
            flags,
            duration,
            ai_flags,
            ik_flags,
            blend_in_ms,
            blend_out_ms,
        } => {
            for text in [dictionary, name] {
                let bytes = &text.as_bytes()[..text.len().min(usize::from(u8::MAX))];
                out.u8(bytes.len() as u8);
                out.0.extend_from_slice(bytes);
            }
            out.u32(*flags as u32);
            out.u32(*duration as u32);
            out.u32(*ai_flags as u32);
            out.u32(*ik_flags as u32);
            out.u16(*blend_in_ms);
            out.u16(*blend_out_ms);
        }
        Task::Combat { target } => out.varint(*target),
        Task::Turn { heading } => out.u32(*heading),
        Task::Ride { player } => out.varint(*player),
    }
}

/// Read a detail for an entity of kind `kind` into `entity`.
pub(super) fn read_detail(input: &mut Reader<'_>, entity: &mut PackedEntity) -> Result<(), Error> {
    use crate::entity::{Detail, Kind, ObjectDetail, PedDetail, Role};
    match Kind::from_code(entity.kind & !crate::entity::STREET).ok_or(Error::BadFrame)? {
        Kind::Vehicle => {
            entity.seats = read_seats(input)?;
            entity.detail = Detail::vehicle(read_vehicle(input)?);
        }
        Kind::Ped => {
            let weapon = input.u32()?;
            let group = input.u32()?;
            let max_health = input.u16()?;
            let flags = input.u8()?;
            let task_number = input.u16()?;
            let task = read_task(input)?;
            entity.seats.clear();
            entity.detail = Detail::Ped(PedDetail {
                weapon,
                group,
                max_health,
                flags,
                task,
                task_number,
            });
        }
        Kind::Object => {
            let role = Role::from_code(input.u8()?).ok_or(Error::BadFrame)?;
            let flags = input.u8()?;
            let mut detail = ObjectDetail::new(role, flags);
            if role == Role::Door {
                (detail.door, detail.held) = crate::held_door::read(input)?;
            }
            entity.seats.clear();
            entity.detail = Detail::Object(detail);
        }
    }
    Ok(())
}

/// A vehicle's seats: each seat taken once, by one player.
fn read_seats(input: &mut Reader<'_>) -> Result<crate::entity::Seats, Error> {
    let count = input.u8()?;
    let mut seats: crate::entity::Seats = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let seat = input.u8()? as i8;
        let player = input.varint()?;
        if !(crate::DRIVER..=crate::MAX_SEAT).contains(&seat)
            || player == 0
            || seats.iter().any(|(s, p)| *s == seat || *p == player)
        {
            return Err(Error::BadFrame);
        }
        seats.push((seat, player));
    }
    Ok(seats)
}

/// A ped's task, by its code.
fn read_task(input: &mut Reader<'_>) -> Result<crate::entity::Task, Error> {
    use crate::entity::Task;
    let entity_id = |value: u64| crate::entity::EntityId::new(value).ok_or(Error::BadFrame);
    Ok(match input.u8()? {
        0 => Task::Stand,
        1 => Task::Wander,
        2 => Task::GoTo {
            to: input.three_u32()?,
            speed: input.u16()?,
        },
        3 => Task::Follow {
            target: input.varint()?,
            offset: input.three_i16()?,
            speed: input.u16()?,
        },
        4 => Task::EnterVehicle {
            vehicle: entity_id(input.varint()?)?,
            seat: input.u8()? as i8,
        },
        5 => Task::LeaveVehicle {
            vehicle: entity_id(input.varint()?)?,
        },
        6 => {
            let mut text = || -> Result<String, Error> {
                let length = usize::from(input.u8()?);
                let (head, rest) = input.0.split_at_checked(length).ok_or(Error::BadFrame)?;
                input.0 = rest;
                String::from_utf8(head.to_vec()).map_err(|_| Error::BadFrame)
            };
            let dictionary = text()?;
            let name = text()?;
            Task::Animation {
                dictionary,
                name,
                flags: input.u32()? as i32,
                duration: input.u32()? as i32,
                ai_flags: input.u32()? as i32,
                ik_flags: input.u32()? as i32,
                blend_in_ms: input.u16()?,
                blend_out_ms: input.u16()?,
            }
        }
        7 => Task::Combat {
            target: input.varint()?,
        },
        8 => Task::Turn {
            heading: input.u32()?,
        },
        9 => Task::Ride {
            player: input.varint()?,
        },
        _ => return Err(Error::BadFrame),
    })
}

/// The bytes `entity`'s entry takes against `base`: 0 when it did not change. Counted without
/// writing the entry (a server sizes every entity near each viewer at every sync); only a
/// changed detail is written to be measured.
pub fn entity_entry_size(
    id: EntityId,
    entity: Option<&PackedEntity>,
    base: Option<&PackedEntity>,
) -> usize {
    let head = varint_len(u64::from(id.get())) + 1;
    let Some(entity) = entity else {
        return head;
    };
    let mask = entity_changed(entity, base);
    if mask == 0 {
        return 0;
    }
    let parts = [
        (entity_part::SPAWN, SPAWN_BYTES),
        (entity_part::POSITION, POSITION_BYTES),
        (entity_part::ROTATION, ROTATION_BYTES),
        (entity_part::VELOCITY, VELOCITY_BYTES),
        (entity_part::STATUS, STATUS_BYTES),
        (
            entity_part::CONTROL,
            varint_len(entity.simulator) + varint_len(u64::from(entity.generation)) + TAKE_BYTES,
        ),
    ];
    let mut size = head
        + parts
            .iter()
            .filter(|(bit, _)| mask & bit != 0)
            .map(|(_, bytes)| bytes)
            .sum::<usize>();
    if mask & entity_part::DETAIL != 0 {
        let mut out = Writer::default();
        write_detail(&mut out, entity);
        size += out.0.len();
    }
    size
}

/// The bytes [`Writer::varint`] writes for `v`.
pub(super) fn varint_len(v: u64) -> usize {
    ((u64::BITS - v.leading_zeros()).max(1) as usize).div_ceil(VARINT_BITS as usize)
}

/// Read an entity's entry against what the game knew of it (`base`); `None` for removed.
pub(super) fn read_entity(
    input: &mut Reader<'_>,
    base: Option<&PackedEntity>,
) -> Result<(EntityId, Option<PackedEntity>), Error> {
    let id = EntityId::new(input.varint()?).ok_or(Error::BadFrame)?;
    let mask = input.u8()?;
    if mask == entity_part::REMOVED {
        return Ok((id, None));
    }
    if mask & entity_part::REMOVED != 0 || mask == 0 {
        return Err(Error::BadFrame);
    }
    let mut entity = match base {
        Some(base) => base.clone(),
        None if mask == entity_part::ALL => PackedEntity {
            kind: 0,
            model: 0,
            body: PackedBody {
                position: [0; 3],
                rotation: [0; 3],
                velocity: [0; 3],
                engine: 0,
                body: 0,
                flags: 0,
                doors: 0,
                inputs: PackedInputs::default(),
            },
            simulator: 0,
            generation: 0,
            take: crate::entity::Take::NONE,
            seats: Vec::new(),
            detail: crate::entity::Detail::None,
        },
        None => return Err(Error::BadFrame),
    };
    if mask & entity_part::SPAWN != 0 {
        entity.kind = input.u8()?;
        entity.model = input.u64()?;
    }
    if mask & entity_part::POSITION != 0 {
        entity.body.position = input.three_u32()?;
    }
    if mask & entity_part::ROTATION != 0 {
        entity.body.rotation = input.three_i16()?;
    }
    if mask & entity_part::VELOCITY != 0 {
        entity.body.velocity = input.three_i16()?;
        entity.body.inputs = PackedInputs::from_bytes(input.take()?);
    }
    if mask & entity_part::STATUS != 0 {
        entity.body.engine = input.i16()?;
        entity.body.body = input.u16()?;
        entity.body.flags = input.u16()?;
        entity.body.doors = input.u8()?;
    }
    if mask & entity_part::CONTROL != 0 {
        entity.simulator = input.varint()?;
        entity.generation = u32::try_from(input.varint()?).map_err(|_| Error::BadFrame)?;
        entity.take = crate::entity::Take {
            parts: input.u8()?,
            doors: input.u8()?,
        };
    }
    if mask & entity_part::DETAIL != 0 {
        read_detail(input, &mut entity)?;
    }
    // Every entity must stand for a real one.
    crate::entity::Shared::read(id, &entity)?;
    Ok((id, Some(entity)))
}
