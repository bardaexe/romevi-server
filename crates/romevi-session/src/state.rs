// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' and shared entities' state on the wire (protocol 15): packed binary, sent as deltas.
//!
//! Every 50 ms a game sends its player's state and the state of the entities it simulates
//! ([`Sync`]), and the server answers with the state of the players and entities near it
//! ([`View`]). Both travel as QUIC datagrams on the `MOTION` lane (`datagram`): a sync in one,
//! a view in up to nine parts.
//!
//! **Packed.** A sample is quantized once ([`Packed`]): positions are the f32 bits, a heading
//! 1/65536 of a turn, velocities centimetres a second, vehicle rotations hundredths of a degree.
//! What two ends compare and keep is the packed form, so a delta's baseline is the same bytes on
//! both.
//!
//! **Deltas.** A player's entry starts with a mask of the parts it carries ([`part`]); a part
//! that did not change since the baseline is left out, so a player at rest costs two bytes. A
//! game names the last view it decoded (`ack`) and the server encodes against what it sent in
//! that view (`base`); the server names the last sample of the game's it decoded and the game
//! encodes its own against that. An end that no longer has the baseline asked for sends in
//! full (`base` 0). A view lists every player in range: one it no longer lists is out of range.
//!
//! **Entities** go the other way round: what a game knows of them after a view ([`Seen`]) is
//! what it knew after the view that view is a delta against, with the view's entries applied.
//! An entity that did not change since then is not in the view at all (a vehicle at rest costs
//! nothing); one that changed is sent as the parts that changed ([`entity_part`]); one the game
//! should forget (deleted, or out of range) is sent as removed. A full view (`base` 0) starts
//! from nothing. A game reports the entities it simulates ([`crate::entity::Report`]) only
//! when they changed since the sync the server last confirmed, each in full.

use std::collections::{BTreeMap, VecDeque};

use crate::entity::{EntityId, PackedBody, PackedEntity, Report};
use crate::{Action, Combat, Error, Gait, PlayerId, Ride, Transform, action};

/// The parts of a player's entry, as bits of its mask.
pub mod part {
    pub const POSITION: u8 = 1 << 0;
    pub const HEADING: u8 = 1 << 1;
    pub const VELOCITY: u8 = 1 << 2;
    /// Gait and action flags.
    pub const MOVE: u8 = 1 << 3;
    pub const MODEL: u8 = 1 << 4;
    pub const RIDE: u8 = 1 << 5;
    pub const COMBAT: u8 = 1 << 6;
    /// The player has no pose (loading, or gone from the world); nothing follows.
    pub const ABSENT: u8 = 1 << 7;
    pub const ALL: u8 = (1 << 7) - 1;
}

/// The parts of an entity's entry in a view, as bits of its mask.
pub mod entity_part {
    /// Its kind and model: sent when a game first learns of it.
    pub const SPAWN: u8 = 1 << 0;
    pub const POSITION: u8 = 1 << 1;
    pub const ROTATION: u8 = 1 << 2;
    pub const VELOCITY: u8 = 1 << 3;
    /// Engine and body health, and the status flags.
    pub const STATUS: u8 = 1 << 4;
    /// The simulating player and the generation.
    pub const CONTROL: u8 = 1 << 5;
    /// What the server decided beside the body: a vehicle's seats, a ped's or an object's
    /// detail ([`crate::entity::Detail`]).
    pub const DETAIL: u8 = 1 << 6;
    /// A vehicle's detail is its seats.
    pub const SEATS: u8 = DETAIL;
    /// The game forgets it (deleted, or out of range); nothing follows.
    pub const REMOVED: u8 = 1 << 7;
    pub const ALL: u8 = (1 << 7) - 1;
}

/// The most entities one view carries entries for, and one sync reports.
pub const MAX_VIEW_ENTITIES: usize = 1024;
pub const MAX_REPORTS: usize = 16;
/// The bytes of one report: an id and a generation of at most 5 bytes each, and a full body.
pub const MAX_REPORT_BYTES: usize = 5 + 5 + 30;

/// How many views or samples an end keeps as baselines: 1.6 s at 20 a second.
pub const BASELINES: usize = 32;

/// The largest entry: a full sample with a ride and an aim point.
pub const MAX_ENTRY: usize = 10 + 1 + 12 + 2 + 6 + 3 + 8 + 34 + 21;

/// A vehicle as it travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedRide {
    pub model: u64,
    pub seat: i8,
    pub position: [u32; 3],
    pub rotation: [i16; 3],
    pub velocity: [i16; 3],
}

/// A fighting state as it travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedCombat {
    pub weapon: u32,
    pub health: u16,
    pub max_health: u16,
    pub aim: Option<[u32; 3]>,
}

/// A sample as it travels: what both ends compare and keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packed {
    pub position: [u32; 3],
    pub heading: u16,
    pub velocity: [i16; 3],
    pub gait: u8,
    pub flags: u16,
    pub model: u64,
    pub ride: Option<PackedRide>,
    pub combat: Option<PackedCombat>,
}

fn bits(values: [f32; 3]) -> [u32; 3] {
    values.map(f32::to_bits)
}

fn floats(values: [u32; 3]) -> [f32; 3] {
    values.map(f32::from_bits)
}

/// Centimetres a second, saturating at ±327 m/s.
fn centi(value: f32) -> i16 {
    (value * 100.0).round().clamp(-32767.0, 32767.0) as i16
}

fn uncenti(value: i16) -> f32 {
    f32::from(value) / 100.0
}

fn turn(heading: f32) -> u16 {
    let turns = heading.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
    ((turns * 65536.0).round() as u32 & 0xFFFF) as u16
}

fn unturn(value: u16) -> f32 {
    let angle = f32::from(value) / 65536.0 * std::f32::consts::TAU;
    // Back in (-π, π], as headings are read from the game.
    if angle > std::f32::consts::PI {
        angle - std::f32::consts::TAU
    } else {
        angle
    }
}

/// Hundredths of a degree, wrapped into ±180°.
fn centidegrees(value: f32) -> i16 {
    let wrapped = (value + 180.0).rem_euclid(360.0) - 180.0;
    (wrapped * 100.0).round().clamp(-18000.0, 18000.0) as i16
}

impl Packed {
    /// Quantize a sample.
    pub fn pack(pose: Transform) -> Self {
        let action = pose.action();
        Self {
            position: bits(pose.position()),
            heading: turn(pose.heading()),
            velocity: action.velocity.map(centi),
            gait: action.gait as u8,
            flags: action.flags & action::KNOWN,
            model: pose.model(),
            ride: pose.ride().map(|ride| PackedRide {
                model: ride.model,
                seat: ride.seat,
                position: bits(ride.position),
                rotation: ride.rotation.map(centidegrees),
                velocity: ride.velocity.map(centi),
            }),
            combat: pose.combat().map(|combat| PackedCombat {
                weapon: combat.weapon,
                health: combat.health,
                max_health: combat.max_health,
                aim: combat.aim.map(bits),
            }),
        }
    }

    /// The sample this stands for; one with a non-finite number or a bad seat is refused.
    pub fn unpack(&self) -> Result<Transform, Error> {
        Transform::new(floats(self.position), unturn(self.heading))?
            .with_action(Action {
                velocity: self.velocity.map(uncenti),
                gait: Gait::from_u8(self.gait).ok_or(Error::BadFrame)?,
                flags: self.flags & action::KNOWN,
            })?
            .with_model(self.model)
            .with_ride(self.ride.map(|ride| Ride {
                model: ride.model,
                seat: ride.seat,
                position: floats(ride.position),
                rotation: ride.rotation.map(|v| f32::from(v) / 100.0),
                velocity: ride.velocity.map(uncenti),
            }))?
            .with_combat(self.combat.map(|combat| Combat {
                weapon: combat.weapon,
                health: combat.health,
                max_health: combat.max_health,
                aim: combat.aim.map(floats),
            }))
    }

    /// The parts that differ from `base`; all of them without one.
    pub fn changed(&self, base: Option<&Self>) -> u8 {
        let Some(base) = base else {
            return part::ALL;
        };
        let mut mask = 0;
        for (bit, differs) in [
            (part::POSITION, self.position != base.position),
            (part::HEADING, self.heading != base.heading),
            (part::VELOCITY, self.velocity != base.velocity),
            (
                part::MOVE,
                self.gait != base.gait || self.flags != base.flags,
            ),
            (part::MODEL, self.model != base.model),
            (part::RIDE, self.ride != base.ride),
            (part::COMBAT, self.combat != base.combat),
        ] {
            if differs {
                mask |= bit;
            }
        }
        mask
    }
}

/// Bytes being written.
#[derive(Default)]
pub(crate) struct Writer(pub Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i16(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    /// LEB128.
    fn varint(&mut self, mut v: u64) {
        loop {
            let byte = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                self.0.push(byte);
                return;
            }
            self.0.push(byte | 0x80);
        }
    }
    fn three_u32(&mut self, v: [u32; 3]) {
        v.into_iter().for_each(|v| self.u32(v));
    }
    fn three_i16(&mut self, v: [i16; 3]) {
        v.into_iter().for_each(|v| self.i16(v));
    }
}

/// Bytes being read; running out is a bad frame.
pub(crate) struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }
    fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (head, rest) = self.0.split_at_checked(N).ok_or(Error::BadFrame)?;
        self.0 = rest;
        head.try_into().map_err(|_| Error::BadFrame)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, Error> {
        self.take().map(u16::from_le_bytes)
    }
    fn i16(&mut self) -> Result<i16, Error> {
        self.take().map(i16::from_le_bytes)
    }
    fn u32(&mut self) -> Result<u32, Error> {
        self.take().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Result<u64, Error> {
        self.take().map(u64::from_le_bytes)
    }
    fn varint(&mut self) -> Result<u64, Error> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.u8()?;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(Error::BadFrame)
    }
    fn three_u32(&mut self) -> Result<[u32; 3], Error> {
        Ok([self.u32()?, self.u32()?, self.u32()?])
    }
    fn three_i16(&mut self) -> Result<[i16; 3], Error> {
        Ok([self.i16()?, self.i16()?, self.i16()?])
    }
    fn end(&self) -> Result<(), Error> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Error::BadFrame)
        }
    }
}

fn write_body(out: &mut Writer, body: &PackedBody) {
    out.three_u32(body.position);
    out.three_i16(body.rotation);
    out.three_i16(body.velocity);
    out.i16(body.engine);
    out.u16(body.body);
    out.u16(body.flags);
}

fn read_body(input: &mut Reader<'_>) -> Result<PackedBody, Error> {
    let body = PackedBody {
        position: input.three_u32()?,
        rotation: input.three_i16()?,
        velocity: input.three_i16()?,
        engine: input.i16()?,
        body: input.u16()?,
        flags: input.u16()?,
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
            entity.body.velocity != base.body.velocity,
        ),
        (
            entity_part::STATUS,
            entity.body.engine != base.body.engine
                || entity.body.body != base.body.body
                || entity.body.flags != base.body.flags,
        ),
        (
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
fn write_entity(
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
    }
    if mask & entity_part::STATUS != 0 {
        out.i16(entity.body.engine);
        out.u16(entity.body.body);
        out.u16(entity.body.flags);
    }
    if mask & entity_part::CONTROL != 0 {
        out.varint(entity.simulator);
        out.varint(u64::from(entity.generation));
    }
    if mask & entity_part::DETAIL != 0 {
        write_detail(out, entity);
    }
}

/// A vehicle's seats, or a ped's or an object's detail.
fn write_detail(out: &mut Writer, entity: &PackedEntity) {
    use crate::entity::{Detail, Task};
    match &entity.detail {
        Detail::None => {
            out.u8(entity.seats.len().min(usize::from(u8::MAX)) as u8);
            for (seat, player) in entity.seats.iter().take(usize::from(u8::MAX)) {
                out.u8(*seat as u8);
                out.varint(*player);
            }
        }
        Detail::Ped(ped) => {
            out.u32(ped.weapon);
            out.u32(ped.group);
            out.u16(ped.max_health);
            out.u8(ped.flags);
            out.u16(ped.task_number);
            out.u8(ped.task.code());
            match &ped.task {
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
                } => {
                    for text in [dictionary, name] {
                        let bytes = &text.as_bytes()[..text.len().min(usize::from(u8::MAX))];
                        out.u8(bytes.len() as u8);
                        out.0.extend_from_slice(bytes);
                    }
                    out.u32(*flags as u32);
                    out.u32(*duration as u32);
                    out.u32(*ai_flags as u32);
                }
                Task::Combat { target } => out.varint(*target),
            }
        }
        Detail::Object(object) => {
            out.u8(object.role.code());
            out.u8(object.flags);
            if object.role == crate::entity::Role::Door {
                out.u32(object.door);
            }
        }
    }
}

/// Read a detail for an entity of kind `kind` into `entity`.
fn read_detail(input: &mut Reader<'_>, entity: &mut PackedEntity) -> Result<(), Error> {
    use crate::entity::{Detail, Kind, ObjectDetail, PedDetail, Role, Task};
    let entity_id = |value: u64| crate::entity::EntityId::new(value).ok_or(Error::BadFrame);
    match Kind::from_code(entity.kind & !crate::entity::STREET).ok_or(Error::BadFrame)? {
        Kind::Vehicle => {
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
            entity.seats = seats;
            entity.detail = Detail::None;
        }
        Kind::Ped => {
            let weapon = input.u32()?;
            let group = input.u32()?;
            let max_health = input.u16()?;
            let flags = input.u8()?;
            let task_number = input.u16()?;
            let task = match input.u8()? {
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
                        let (head, rest) =
                            input.0.split_at_checked(length).ok_or(Error::BadFrame)?;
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
                    }
                }
                7 => Task::Combat {
                    target: input.varint()?,
                },
                _ => return Err(Error::BadFrame),
            };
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
            let door = if role == Role::Door { input.u32()? } else { 0 };
            entity.seats.clear();
            entity.detail = Detail::Object(ObjectDetail { role, flags, door });
        }
    }
    Ok(())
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
        (entity_part::SPAWN, 1 + 8),
        (entity_part::POSITION, 12),
        (entity_part::ROTATION, 6),
        (entity_part::VELOCITY, 6),
        (entity_part::STATUS, 6),
        (
            entity_part::CONTROL,
            varint_len(entity.simulator) + varint_len(u64::from(entity.generation)),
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
fn varint_len(v: u64) -> usize {
    ((u64::BITS - v.leading_zeros()).max(1) as usize).div_ceil(7)
}

/// Read an entity's entry against what the game knew of it (`base`); `None` for removed.
fn read_entity(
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
            },
            simulator: 0,
            generation: 0,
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
    }
    if mask & entity_part::STATUS != 0 {
        entity.body.engine = input.i16()?;
        entity.body.body = input.u16()?;
        entity.body.flags = input.u16()?;
    }
    if mask & entity_part::CONTROL != 0 {
        entity.simulator = input.varint()?;
        entity.generation = u32::try_from(input.varint()?).map_err(|_| Error::BadFrame)?;
    }
    if mask & entity_part::DETAIL != 0 {
        read_detail(input, &mut entity)?;
    }
    // Every entity must stand for a real one.
    crate::entity::Shared::read(id, &entity)?;
    Ok((id, Some(entity)))
}

/// Write `sample` as the parts that differ from `base` (all of them without one).
fn write_sample(out: &mut Writer, sample: Option<&Packed>, base: Option<&Packed>) {
    let Some(sample) = sample else {
        out.u8(part::ABSENT);
        return;
    };
    let mask = sample.changed(base);
    out.u8(mask);
    if mask & part::POSITION != 0 {
        out.three_u32(sample.position);
    }
    if mask & part::HEADING != 0 {
        out.u16(sample.heading);
    }
    if mask & part::VELOCITY != 0 {
        out.three_i16(sample.velocity);
    }
    if mask & part::MOVE != 0 {
        out.u8(sample.gait);
        out.u16(sample.flags);
    }
    if mask & part::MODEL != 0 {
        out.u64(sample.model);
    }
    if mask & part::RIDE != 0 {
        match &sample.ride {
            None => out.u8(0),
            Some(ride) => {
                out.u8(1);
                out.u64(ride.model);
                out.u8(ride.seat as u8);
                out.three_u32(ride.position);
                out.three_i16(ride.rotation);
                out.three_i16(ride.velocity);
            }
        }
    }
    if mask & part::COMBAT != 0 {
        match &sample.combat {
            None => out.u8(0),
            Some(combat) => {
                out.u8(if combat.aim.is_some() { 2 } else { 1 });
                out.u32(combat.weapon);
                out.u16(combat.health);
                out.u16(combat.max_health);
                if let Some(aim) = combat.aim {
                    out.three_u32(aim);
                }
            }
        }
    }
}

/// Read a sample written against `base`. A delta (a mask without every part) needs a base.
fn read_sample(input: &mut Reader<'_>, base: Option<&Packed>) -> Result<Option<Packed>, Error> {
    let mask = input.u8()?;
    if mask == part::ABSENT {
        return Ok(None);
    }
    if mask & part::ABSENT != 0 {
        return Err(Error::BadFrame);
    }
    let mut sample = match base {
        Some(base) => *base,
        None if mask == part::ALL => Packed {
            position: [0; 3],
            heading: 0,
            velocity: [0; 3],
            gait: 0,
            flags: 0,
            model: 0,
            ride: None,
            combat: None,
        },
        None => return Err(Error::BadFrame),
    };
    if mask & part::POSITION != 0 {
        sample.position = input.three_u32()?;
    }
    if mask & part::HEADING != 0 {
        sample.heading = input.u16()?;
    }
    if mask & part::VELOCITY != 0 {
        sample.velocity = input.three_i16()?;
    }
    if mask & part::MOVE != 0 {
        sample.gait = input.u8()?;
        sample.flags = input.u16()?;
    }
    if mask & part::MODEL != 0 {
        sample.model = input.u64()?;
    }
    if mask & part::RIDE != 0 {
        sample.ride = match input.u8()? {
            0 => None,
            1 => Some(PackedRide {
                model: input.u64()?,
                seat: input.u8()? as i8,
                position: input.three_u32()?,
                rotation: input.three_i16()?,
                velocity: input.three_i16()?,
            }),
            _ => return Err(Error::BadFrame),
        };
    }
    if mask & part::COMBAT != 0 {
        sample.combat = match input.u8()? {
            0 => None,
            kind @ (1 | 2) => Some(PackedCombat {
                weapon: input.u32()?,
                health: input.u16()?,
                max_health: input.u16()?,
                aim: if kind == 2 {
                    Some(input.three_u32()?)
                } else {
                    None
                },
            }),
            _ => return Err(Error::BadFrame),
        };
    }
    // Every sample must stand for a real pose.
    sample.unpack()?;
    Ok(Some(sample))
}

const SYNC_TAG: u8 = b'S';
const VIEW_TAG: u8 = b'V';

/// What a game sends every 50 ms: its own player's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sync {
    /// The world the game is in.
    pub epoch: u64,
    /// This sample's number (wrapping, never 0).
    pub sequence: u32,
    /// The last view the game decoded; 0 for none.
    pub ack: u32,
    /// The sample of its own this one is a delta against; 0 when sent in full.
    pub base: u32,
    pub sample: Option<Packed>,
    /// The entities it simulates that changed since the sync the server last confirmed, each in
    /// full; at most [`MAX_REPORTS`].
    pub reports: Vec<Report>,
}

impl Sync {
    pub fn encode(&self, base: Option<&Packed>) -> Vec<u8> {
        let mut out = Writer::default();
        out.u8(SYNC_TAG);
        out.u64(self.epoch);
        out.u32(self.sequence);
        out.u32(self.ack);
        out.u32(if base.is_some() { self.base } else { 0 });
        write_sample(&mut out, self.sample.as_ref(), base);
        let reports = &self.reports[..self.reports.len().min(MAX_REPORTS)];
        out.u8(reports.len() as u8);
        for report in reports {
            out.varint(u64::from(report.id.get()));
            out.varint(u64::from(report.generation));
            write_body(&mut out, &report.body);
        }
        out.0
    }

    /// Read a sync; `baseline` finds the game's earlier sample by number.
    pub fn decode(bytes: &[u8], baseline: impl Fn(u32) -> Option<Packed>) -> Result<Self, Error> {
        let mut input = Reader::new(bytes);
        if input.u8()? != SYNC_TAG {
            return Err(Error::BadFrame);
        }
        let epoch = input.u64()?;
        let sequence = input.u32()?;
        let ack = input.u32()?;
        let base = input.u32()?;
        let base_sample = match base {
            0 => None,
            number => Some(baseline(number).ok_or(Error::BadFrame)?),
        };
        let sample = read_sample(&mut input, base_sample.as_ref())?;
        let count = usize::from(input.u8()?);
        if count > MAX_REPORTS {
            return Err(Error::BadFrame);
        }
        let mut reports: Vec<Report> = Vec::with_capacity(count);
        for _ in 0..count {
            let id = EntityId::new(input.varint()?).ok_or(Error::BadFrame)?;
            let generation = u32::try_from(input.varint()?).map_err(|_| Error::BadFrame)?;
            let body = read_body(&mut input)?;
            if reports.iter().any(|report| report.id == id) {
                return Err(Error::BadFrame);
            }
            reports.push(Report {
                id,
                generation,
                body,
            });
        }
        input.end()?;
        if sequence == 0 {
            return Err(Error::BadFrame);
        }
        Ok(Self {
            epoch,
            sequence,
            ack,
            base,
            sample,
            reports,
        })
    }
}

/// What the server sends a game in answer: the players near it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// This view's number for this game (wrapping, never 0).
    pub number: u32,
    /// The server's clock, in milliseconds since it started (wrapping): when these were current.
    pub time: u32,
    /// The view this one is a delta against; 0 when sent in full.
    pub base: u32,
    /// The last sample of the game's the server decoded; 0 for none.
    pub ack: u32,
    /// The roster's revision: when it differs from the one the game holds, it asks again.
    pub revision: u64,
    pub epoch: u64,
    /// Every player in range, nearest first, with their state.
    pub players: Vec<(PlayerId, Option<Packed>)>,
    /// The entities that changed since the baseline, each with its whole state now, or `None`
    /// when the game is to forget it.
    pub entities: Vec<(EntityId, Option<PackedEntity>)>,
}

/// The most players one view lists.
pub const MAX_VIEW: usize = 64;

/// What a game knows after a view: the players it listed, and every entity it was told of
/// and not told to forget. The baseline of the next deltas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub players: BTreeMap<PlayerId, Option<Packed>>,
    pub entities: BTreeMap<EntityId, PackedEntity>,
}

impl View {
    /// What the game knows after this view, given what it knew after its baseline (`base`,
    /// none for a full view).
    pub fn seen(&self, base: Option<&Seen>) -> Seen {
        let mut entities = base.map(|base| base.entities.clone()).unwrap_or_default();
        for (id, entity) in &self.entities {
            match entity {
                Some(entity) => {
                    entities.insert(*id, entity.clone());
                }
                None => {
                    entities.remove(id);
                }
            }
        }
        Seen {
            players: self.players.iter().copied().collect(),
            entities,
        }
    }

    pub fn encode(&self, base: Option<&Seen>) -> Vec<u8> {
        let mut out = Writer::default();
        out.u8(VIEW_TAG);
        out.u32(self.number);
        out.u32(self.time);
        out.u32(if base.is_some() { self.base } else { 0 });
        out.u32(self.ack);
        out.u64(self.revision);
        out.u64(self.epoch);
        out.u8(self.players.len().min(MAX_VIEW) as u8);
        for (id, sample) in self.players.iter().take(MAX_VIEW) {
            out.varint(id.get());
            let before = base
                .and_then(|base| base.players.get(id))
                .and_then(Option::as_ref);
            write_sample(&mut out, sample.as_ref(), before);
        }
        // The count is written once the entries that changed are known.
        let count_at = out.0.len();
        out.u16(0);
        let mut count = 0u16;
        for (id, entity) in self.entities.iter().take(MAX_VIEW_ENTITIES) {
            let before = base.and_then(|base| base.entities.get(id));
            let length = out.0.len();
            write_entity(&mut out, *id, entity.as_ref(), before);
            if out.0.len() > length {
                count += 1;
            }
        }
        out.0[count_at..count_at + 2].copy_from_slice(&count.to_le_bytes());
        out.0
    }

    /// Read a view; `baseline` finds what the game knew after an earlier view, by number.
    pub fn decode(bytes: &[u8], baseline: impl Fn(u32) -> Option<Seen>) -> Result<Self, Error> {
        let mut input = Reader::new(bytes);
        if input.u8()? != VIEW_TAG {
            return Err(Error::BadFrame);
        }
        let number = input.u32()?;
        let time = input.u32()?;
        let base = input.u32()?;
        let ack = input.u32()?;
        let revision = input.u64()?;
        let epoch = input.u64()?;
        let count = usize::from(input.u8()?);
        if number == 0 || count > MAX_VIEW {
            return Err(Error::BadFrame);
        }
        let before = match base {
            0 => None,
            number => Some(baseline(number).ok_or(Error::BadFrame)?),
        };
        let mut players: Vec<(PlayerId, Option<Packed>)> = Vec::with_capacity(count);
        for _ in 0..count {
            let id = PlayerId::new(input.varint()?);
            if id.get() == 0 || players.iter().any(|(seen, _)| *seen == id) {
                return Err(Error::BadFrame);
            }
            let base = before
                .as_ref()
                .and_then(|before| before.players.get(&id))
                .and_then(Option::as_ref);
            players.push((id, read_sample(&mut input, base)?));
        }
        let count = usize::from(input.u16()?);
        if count > MAX_VIEW_ENTITIES {
            return Err(Error::BadFrame);
        }
        let mut entities: Vec<(EntityId, Option<PackedEntity>)> = Vec::with_capacity(count);
        for _ in 0..count {
            // The id is read twice: once to find the entity's baseline, once as the entry's.
            let mut peek = Reader::new(input.0);
            let id = EntityId::new(peek.varint()?).ok_or(Error::BadFrame)?;
            let known = before.as_ref().and_then(|before| before.entities.get(&id));
            let (id, entity) = read_entity(&mut input, known)?;
            if entities.iter().any(|(seen, _)| *seen == id) {
                return Err(Error::BadFrame);
            }
            entities.push((id, entity));
        }
        input.end()?;
        Ok(Self {
            number,
            time,
            base,
            ack,
            revision,
            epoch,
            players,
            entities,
        })
    }
}

/// The last [`BASELINES`] things an end sent or decoded, by number.
#[derive(Clone, Debug)]
pub struct Baselines<T> {
    kept: VecDeque<(u32, T)>,
}

impl<T> Default for Baselines<T> {
    fn default() -> Self {
        Self {
            kept: VecDeque::new(),
        }
    }
}

impl<T: Clone> Baselines<T> {
    pub fn keep(&mut self, number: u32, value: T) {
        if self.kept.len() == BASELINES {
            self.kept.pop_front();
        }
        self.kept.retain(|(kept, _)| *kept != number);
        self.kept.push_back((number, value));
    }

    pub fn get(&self, number: u32) -> Option<T> {
        self.kept
            .iter()
            .rev()
            .find(|(kept, _)| *kept == number)
            .map(|(_, value)| value.clone())
    }

    pub fn latest(&self) -> Option<&(u32, T)> {
        self.kept.back()
    }

    pub fn clear(&mut self) {
        self.kept.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DRIVER, action};

    /// A pose with every part present: sprinting while aiming from a car's driver's seat.
    fn full() -> Transform {
        Transform::new([1.0, -2.5, 30.25], 1.0)
            .unwrap()
            .with_action(Action {
                velocity: [4.2, -0.75, 0.5],
                gait: Gait::Sprint,
                flags: action::AIMING | action::SHOOTING | action::IN_VEHICLE,
            })
            .unwrap()
            .with_model(0x6B13_B6B4_3F95_9856)
            .with_ride(Some(Ride {
                model: 0x0000_00A1_B2C3_D4E5,
                seat: DRIVER,
                position: [212.25, -87.5, 14.75],
                rotation: [0.5, -2.25, 179.0],
                velocity: [18.5, -6.25, 0.25],
            }))
            .unwrap()
            .with_combat(Some(Combat {
                weapon: 0x1B06_D571,
                health: 160,
                max_health: 200,
                aim: Some([40.5, -12.25, 31.0]),
            }))
            .unwrap()
    }

    #[test]
    fn a_sample_survives_packing_within_its_quantum() {
        let pose = full();
        let back = Packed::pack(pose).unpack().unwrap();
        assert_eq!(back.position(), pose.position());
        assert!((back.heading() - pose.heading()).abs() < 1e-3);
        assert_eq!(back.action().gait, Gait::Sprint);
        assert_eq!(back.action().flags, pose.action().flags);
        assert!((back.action().velocity[0] - 4.2).abs() < 0.01);
        assert_eq!(back.ride().unwrap().rotation, [0.5, -2.25, 179.0]);
        assert_eq!(back.combat(), pose.combat());
        assert_eq!(back.model(), pose.model());
        // Packing what was unpacked changes nothing: both ends keep the same baseline.
        assert_eq!(Packed::pack(back), Packed::pack(pose));
        // Headings come back in (-π, π].
        let west = Transform::new([0.0; 3], -3.0).unwrap();
        assert!((Packed::pack(west).unpack().unwrap().heading() + 3.0).abs() < 1e-3);
    }

    #[test]
    fn a_player_at_rest_costs_two_bytes_and_a_change_only_its_part() {
        let id = PlayerId::new(3);
        let still = Packed::pack(full());
        let mut moved = still;
        moved.position[0] = 2.0f32.to_bits();
        let first = View {
            number: 1,
            time: 100,
            base: 0,
            ack: 0,
            revision: 4,
            epoch: 0,
            players: vec![(id, Some(still))],
            entities: vec![],
        };
        let full_bytes = first.encode(None);
        let keep = first.seen(None);
        let second = View {
            number: 2,
            time: 150,
            base: 1,
            players: vec![(id, Some(still))],
            ..first.clone()
        };
        let resting = second.encode(Some(&keep));
        // The header, then the player's id and an empty mask, then no entities.
        assert_eq!(resting.len(), 34 + 2 + 2);
        assert_eq!(full_bytes.len(), 34 + MAX_ENTRY - 9 + 2);
        let third = View {
            number: 3,
            players: vec![(id, Some(moved))],
            ..second.clone()
        };
        let moving = third.encode(Some(&keep));
        assert_eq!(moving.len(), resting.len() + 12);
        let lookup = |number: u32| (number == 1).then(|| keep.clone());
        assert_eq!(View::decode(&full_bytes, lookup).unwrap(), first);
        assert_eq!(View::decode(&resting, lookup).unwrap(), second);
        assert_eq!(View::decode(&moving, lookup).unwrap(), third);
        // Without the baseline a delta cannot be read.
        assert!(View::decode(&moving, |_| None).is_err());
    }

    fn car(x: f32) -> PackedEntity {
        PackedEntity {
            kind: crate::entity::Kind::Vehicle.code(),
            model: 0x1234_5678_9ABC,
            body: PackedBody::pack(&crate::entity::Body::at([x, 2.0, 3.0], 90.0)).unwrap(),
            simulator: 4,
            generation: 2,
            seats: vec![(DRIVER, 4), (0, 7)],
            detail: crate::entity::Detail::None,
        }
    }

    #[test]
    fn an_entity_at_rest_costs_nothing_and_a_change_only_its_part() {
        let id = EntityId::new(u64::from(crate::entity::ENTITY_BASE) + 1).unwrap();
        let first = View {
            number: 1,
            time: 0,
            base: 0,
            ack: 0,
            revision: 0,
            epoch: 0,
            players: vec![],
            entities: vec![(id, Some(car(1.0)))],
        };
        let full_bytes = first.encode(None);
        let known = first.seen(None);
        assert_eq!(known.entities.get(&id), Some(&car(1.0)));
        // At rest: not even listed.
        let still = View {
            number: 2,
            base: 1,
            entities: vec![(id, Some(car(1.0)))],
            ..first.clone()
        };
        let still_bytes = still.encode(Some(&known));
        assert_eq!(still_bytes.len(), 34 + 2);
        // Moved: its id, a mask and the position.
        let moved = View {
            number: 3,
            base: 1,
            entities: vec![(id, Some(car(5.0)))],
            ..first.clone()
        };
        let moved_bytes = moved.encode(Some(&known));
        assert_eq!(moved_bytes.len(), 34 + 2 + 3 + 1 + 12);
        // Removed: its id and a mask.
        let gone = View {
            number: 4,
            base: 1,
            entities: vec![(id, None)],
            ..first.clone()
        };
        let gone_bytes = gone.encode(Some(&known));
        assert_eq!(gone_bytes.len(), 34 + 2 + 3 + 1);
        let lookup = |number: u32| (number == 1).then(|| known.clone());
        assert_eq!(View::decode(&full_bytes, lookup).unwrap(), first);
        let read = View::decode(&moved_bytes, lookup).unwrap();
        assert_eq!(read.seen(Some(&known)).entities[&id], car(5.0));
        let read = View::decode(&gone_bytes, lookup).unwrap();
        assert!(read.seen(Some(&known)).entities.is_empty());
        assert!(
            View::decode(&still_bytes, lookup)
                .unwrap()
                .entities
                .is_empty()
        );
        // A delta without its baseline, or a full view without the whole entity, is refused.
        assert!(View::decode(&moved_bytes, |_| None).is_err());
        let mut out = Writer::default();
        write_entity(&mut out, id, Some(&car(5.0)), Some(&car(1.0)));
        assert!(read_entity(&mut Reader::new(&out.0), None).is_err());
        // An entity id must be one: a player's id is not.
        let mut bad = Writer::default();
        bad.varint(5);
        bad.u8(entity_part::REMOVED);
        assert!(read_entity(&mut Reader::new(&bad.0), None).is_err());
        // A seat taken twice is not a state.
        let twice = PackedEntity {
            seats: vec![(DRIVER, 4), (DRIVER, 7)],
            ..car(1.0)
        };
        let mut out = Writer::default();
        write_entity(&mut out, id, Some(&twice), None);
        assert!(read_entity(&mut Reader::new(&out.0), None).is_err());
    }

    #[test]
    fn an_entry_s_counted_size_is_what_is_written() {
        use crate::entity::Task;
        let written = |id: EntityId, entity: Option<&PackedEntity>, base: Option<&PackedEntity>| {
            let mut out = Writer::default();
            write_entity(&mut out, id, entity, base);
            out.0.len()
        };
        let base = car(1.0);
        let mut changes = vec![
            car(1.0),
            car(5.0),
            PackedEntity {
                simulator: 300,
                generation: 70_000,
                ..car(5.0)
            },
            PackedEntity {
                model: 9,
                kind: crate::entity::Kind::Ped.code(),
                ..car(1.0)
            },
            PackedEntity {
                seats: vec![(DRIVER, 1 << 40)],
                ..car(1.0)
            },
            PackedEntity {
                body: PackedBody::pack(&crate::entity::Body {
                    velocity: [3.0, 0.0, 0.0],
                    engine: 10.0,
                    ..crate::entity::Body::at([1.0, 2.0, 3.0], 10.0)
                })
                .unwrap(),
                ..car(1.0)
            },
            ped(Task::Wander),
            ped(Task::Animation {
                dictionary: "amb@world".into(),
                name: "idle".into(),
                flags: 1,
                duration: -1,
                ai_flags: 0,
            }),
        ];
        changes.push(PackedEntity {
            simulator: 0,
            ..ped(Task::Stand)
        });
        for raw in [u64::from(crate::entity::ENTITY_BASE), u64::from(u32::MAX)] {
            let id = EntityId::new(raw).unwrap();
            assert_eq!(entity_entry_size(id, None, None), written(id, None, None));
            for entity in &changes {
                for base in [None, Some(&base), Some(&changes[6])] {
                    assert_eq!(
                        entity_entry_size(id, Some(entity), base),
                        written(id, Some(entity), base),
                        "{entity:?} against {base:?}"
                    );
                }
            }
        }
        assert_eq!(
            entity_entry_size(
                EntityId::new(u64::from(crate::entity::ENTITY_BASE)).unwrap(),
                Some(&base),
                Some(&base)
            ),
            0
        );
        for v in [
            0,
            1,
            127,
            128,
            16_383,
            16_384,
            u64::from(u32::MAX),
            u64::MAX,
        ] {
            let mut out = Writer::default();
            out.varint(v);
            assert_eq!(varint_len(v), out.0.len(), "{v}");
        }
    }

    fn ped(task: crate::entity::Task) -> PackedEntity {
        use crate::entity::{Body, Detail, Kind, PedDetail, ped_flag};
        PackedEntity {
            kind: Kind::Ped.code(),
            model: 0x0B88_1AEE,
            body: PackedBody::pack(&Body {
                engine: 200.0,
                body: 50.0,
                ..Body::at([10.0, 2.0, 3.0], 45.0)
            })
            .unwrap(),
            simulator: 4,
            generation: 1,
            seats: vec![],
            detail: Detail::Ped(PedDetail {
                weapon: 0x1B06_D571,
                group: 0x8A1F_00C1,
                max_health: 200,
                flags: ped_flag::INVINCIBLE,
                task,
                task_number: 3,
            }),
        }
    }

    #[test]
    fn peds_and_objects_carry_their_detail_and_a_change_of_task_costs_only_the_detail() {
        use crate::entity::{Detail, Kind, ObjectDetail, Role, Task, object_flag};
        let base = u64::from(crate::entity::ENTITY_BASE);
        let (guard, door) = (
            EntityId::new(base + 1).unwrap(),
            EntityId::new(base + 2).unwrap(),
        );
        let door_state = |flags| PackedEntity {
            kind: Kind::Object.code(),
            model: 0x1234,
            body: PackedBody::pack(&crate::entity::Body::at([1.0, 1.0, 1.0], 0.0)).unwrap(),
            simulator: 0,
            generation: 1,
            seats: vec![],
            detail: Detail::Object(ObjectDetail {
                role: Role::Door,
                flags,
                door: 0xD00D,
            }),
        };
        let tasks = [
            Task::Stand,
            Task::Wander,
            Task::go_to([5.0, -6.0, 7.0], 2.0).unwrap(),
            Task::follow(3, [1.0, 0.0, 0.0], 1.5).unwrap(),
            Task::EnterVehicle {
                vehicle: EntityId::new(base + 9).unwrap(),
                seat: DRIVER,
            },
            Task::LeaveVehicle {
                vehicle: EntityId::new(base + 9).unwrap(),
            },
            Task::Animation {
                dictionary: "amb@world_human_guard_patrol@male@base".into(),
                name: "base".into(),
                flags: 1,
                duration: -1,
                ai_flags: 1,
            },
            Task::Combat { target: base + 5 },
        ];
        for task in tasks {
            let first = View {
                number: 1,
                time: 0,
                base: 0,
                ack: 0,
                revision: 0,
                epoch: 0,
                players: vec![],
                entities: vec![
                    (guard, Some(ped(task.clone()))),
                    (door, Some(door_state(object_flag::LOCKED))),
                ],
            };
            let bytes = first.encode(None);
            assert!(bytes.len() < datagram_room(), "{}", bytes.len());
            assert_eq!(View::decode(&bytes, |_| None).unwrap(), first, "{task:?}");
        }
        // One of the streets' own (phase 5) says so in its kind byte, and reads as a ped.
        let walker = PackedEntity {
            kind: Kind::Ped.code() | crate::entity::STREET,
            ..ped(Task::Wander)
        };
        let street = View {
            number: 1,
            time: 0,
            base: 0,
            ack: 0,
            revision: 0,
            epoch: 0,
            players: vec![],
            entities: vec![(guard, Some(walker.clone()))],
        };
        let read = View::decode(&street.encode(None), |_| None).unwrap();
        assert_eq!(read, street);
        let shared = crate::entity::Shared::read(guard, &walker).unwrap();
        assert!(shared.street && shared.kind == Kind::Ped);
        assert!(
            !crate::entity::Shared::read(guard, &ped(Task::Wander))
                .unwrap()
                .street
        );
        // Known, then told to stand still and unlocked: only the details travel.
        let known = View {
            number: 1,
            time: 0,
            base: 0,
            ack: 0,
            revision: 0,
            epoch: 0,
            players: vec![],
            entities: vec![
                (guard, Some(ped(Task::Wander))),
                (door, Some(door_state(object_flag::LOCKED))),
            ],
        }
        .seen(None);
        let mut stand = ped(Task::Stand);
        if let Detail::Ped(detail) = &mut stand.detail {
            detail.task_number = 4;
        }
        let next = View {
            number: 2,
            time: 0,
            base: 1,
            ack: 0,
            revision: 0,
            epoch: 0,
            players: vec![],
            entities: vec![(guard, Some(stand)), (door, Some(door_state(0)))],
        };
        let bytes = next.encode(Some(&known));
        let header = 34 + 2;
        let ped_entry = 3 + 1 + (4 + 4 + 2 + 1 + 2 + 1);
        let door_entry = 3 + 1 + 2 + 4;
        assert_eq!(bytes.len(), header + ped_entry + door_entry);
        let read = View::decode(&bytes, |n| (n == 1).then(|| known.clone())).unwrap();
        assert_eq!(read, next);
        // An animation without a dictionary, or a task code no one knows, is not a task.
        let mut out = Writer::default();
        write_entity(
            &mut out,
            guard,
            Some(&ped(Task::Animation {
                dictionary: String::new(),
                name: "x".into(),
                flags: 0,
                duration: 0,
                ai_flags: 0,
            })),
            None,
        );
        assert!(read_entity(&mut Reader::new(&out.0), None).is_err());
        let mut out = Writer::default();
        write_entity(&mut out, guard, Some(&ped(Task::Wander)), None);
        let last = out.0.len() - 1;
        out.0[last] = 99;
        assert!(read_entity(&mut Reader::new(&out.0), None).is_err());
        // A detail that is not its kind's is refused.
        assert!(
            crate::entity::Shared::read(
                guard,
                &PackedEntity {
                    detail: ped(Task::Stand).detail,
                    ..car(1.0)
                }
            )
            .is_err()
        );
    }

    fn datagram_room() -> usize {
        crate::datagram::CHUNK
    }

    #[test]
    fn a_sync_carries_the_game_s_sample_and_its_acknowledgements() {
        let sample = Packed::pack(full());
        let sync = Sync {
            epoch: 2,
            sequence: 9,
            ack: 40,
            base: 8,
            sample: Some(sample),
            reports: vec![],
        };
        let bytes = sync.encode(Some(&sample));
        assert_eq!(bytes.len(), 1 + 8 + 4 + 4 + 4 + 1 + 1);
        assert_eq!(
            Sync::decode(&bytes, |n| (n == 8).then_some(sample)).unwrap(),
            sync
        );
        let gone = Sync {
            sample: None,
            base: 0,
            ..sync.clone()
        };
        assert_eq!(Sync::decode(&gone.encode(None), |_| None).unwrap(), gone);
        // The entities it simulates, in full.
        let id = EntityId::new(u64::from(crate::entity::ENTITY_BASE)).unwrap();
        let driving = Sync {
            reports: vec![Report {
                id,
                generation: 300,
                body: car(1.0).body,
            }],
            ..gone.clone()
        };
        let bytes = driving.encode(None);
        assert!(bytes.len() <= 1 + 8 + 12 + 1 + 1 + MAX_REPORT_BYTES);
        assert_eq!(Sync::decode(&bytes, |_| None).unwrap(), driving);
        let twice = Sync {
            reports: vec![driving.reports[0], driving.reports[0]],
            ..driving.clone()
        };
        assert!(Sync::decode(&twice.encode(None), |_| None).is_err());
    }

    #[test]
    fn malformed_bytes_are_refused() {
        let sample = Packed::pack(full());
        let bytes = Sync {
            epoch: 1,
            sequence: 1,
            ack: 0,
            base: 0,
            sample: Some(sample),
            reports: vec![],
        }
        .encode(None);
        for cut in 0..bytes.len() {
            assert!(Sync::decode(&bytes[..cut], |_| None).is_err(), "{cut}");
        }
        let mut long = bytes.clone();
        long.push(0);
        assert!(Sync::decode(&long, |_| None).is_err());
        // A non-finite position or an unknown gait is not a pose.
        let mut nan = sample;
        nan.position[0] = f32::NAN.to_bits();
        let mut out = Writer::default();
        write_sample(&mut out, Some(&nan), None);
        assert!(read_sample(&mut Reader::new(&out.0), None).is_err());
        let mut gait = sample;
        gait.gait = 9;
        let mut out = Writer::default();
        write_sample(&mut out, Some(&gait), None);
        assert!(read_sample(&mut Reader::new(&out.0), None).is_err());
        // A view may not list a player twice.
        let id = PlayerId::new(5);
        let twice = View {
            number: 1,
            time: 0,
            base: 0,
            ack: 0,
            revision: 0,
            epoch: 0,
            players: vec![(id, None), (id, None)],
            entities: vec![],
        }
        .encode(None);
        assert!(View::decode(&twice, |_| None).is_err());
        // Nor an entity twice.
        let car_id = EntityId::new(u64::from(crate::entity::ENTITY_BASE)).unwrap();
        let twice = View {
            number: 1,
            time: 0,
            base: 0,
            ack: 0,
            revision: 0,
            epoch: 0,
            players: vec![],
            entities: vec![(car_id, Some(car(1.0))), (car_id, None)],
        }
        .encode(None);
        assert!(View::decode(&twice, |_| None).is_err());
    }

    #[test]
    fn baselines_keep_the_last_ones() {
        let mut kept = Baselines::default();
        for n in 1..=40u32 {
            kept.keep(n, n * 2);
        }
        assert_eq!(kept.get(40), Some(80));
        assert_eq!(kept.get(9), Some(18));
        assert_eq!(kept.get(8), None);
        assert_eq!(kept.latest(), Some(&(40, 80)));
    }
}
