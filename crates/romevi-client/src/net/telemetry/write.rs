// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A batch written in the portal's format (`romevi-portal` `docs/telemetry.md`).

use std::time::{SystemTime, UNIX_EPOCH};

use romevi_session::PlayerId;

use crate::platform::telemetry::{Entity, Record};

/// The record kinds of the batch format (`romevi-portal` `docs/telemetry.md`).
/// A batch's header and one record, in bytes: what a batch is sized for at first.
const HEADER_BYTES: usize = 72;
const RECORD_BYTES: usize = 24;
/// The batch format's version, after its `RVTM` mark.
const FORMAT_VERSION: u32 = 1;
/// A version 4 UUID (RFC 4122): the version in the high four bits of byte 6, the variant in the
/// high two bits of byte 8.
const UUID_VERSION_BYTE: usize = 6;
const UUID_VERSION_KEPT: u8 = 0x0F;
const UUID_VERSION_4: u8 = 0x40;
const UUID_VARIANT_BYTE: usize = 8;
const UUID_VARIANT_KEPT: u8 = 0x3F;
const UUID_VARIANT_RFC_4122: u8 = 0x80;
/// A UUID's hex digits, without its dashes.
const UUID_DIGITS: usize = 32;
const KIND_POSITION: u8 = 1;
const KIND_ACTION: u8 = 2;
const KIND_SHOT: u8 = 3;
const KIND_HIT: u8 = 4;
const KIND_DAMAGE: u8 = 5;
const KIND_DEATH: u8 = 6;
const KIND_DECISION: u8 = 7;

fn put_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_vector(out: &mut Vec<u8>, value: [f32; 3]) {
    value
        .iter()
        .for_each(|c| out.extend_from_slice(&c.to_le_bytes()))
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

impl Record {
    fn players(&self) -> Option<PlayerId> {
        match self {
            Self::Action { entity, .. }
            | Self::Hit { entity, .. }
            | Self::Damage { entity, .. }
            | Self::Decision { entity, .. }
            | Self::Death { killer: entity, .. } => match entity {
                Entity::Player(id) => Some(*id),
                _ => None,
            },
            _ => None,
        }
    }

    /// The record at `t` (milliseconds into the batch): its kind, its time, its fields.
    fn write(&self, t: u32, out: &mut Vec<u8>) {
        let kind = match self {
            Self::Position { .. } => KIND_POSITION,
            Self::Action { .. } => KIND_ACTION,
            Self::Shot { .. } => KIND_SHOT,
            Self::Hit { .. } => KIND_HIT,
            Self::Damage { .. } => KIND_DAMAGE,
            Self::Death { .. } => KIND_DEATH,
            Self::Decision { .. } => KIND_DECISION,
        };
        out.push(kind);
        put_u32(out, t);
        self.write_fields(out);
    }

    /// The record's fields, as its kind lays them out.
    fn write_fields(&self, out: &mut Vec<u8>) {
        match self {
            Self::Position { at, heading } => {
                put_vector(out, *at);
                put_f32(out, *heading);
            }
            Self::Action {
                action,
                weapon,
                entity,
                arg,
            } => {
                out.extend_from_slice(&action.to_le_bytes());
                put_u32(out, *weapon);
                out.push(entity.kind());
                put_u32(out, entity.id());
                out.extend_from_slice(&arg.to_le_bytes());
            }
            Self::Shot {
                weapon,
                origin,
                direction,
            } => {
                put_u32(out, *weapon);
                put_vector(out, *origin);
                put_vector(out, *direction);
            }
            Self::Hit {
                entity,
                weapon,
                bone,
                distance,
            } => {
                out.push(entity.kind());
                put_u32(out, entity.id());
                put_u32(out, *weapon);
                put_u32(out, *bone);
                put_f32(out, *distance);
            }
            Self::Damage {
                given,
                entity,
                weapon,
                bone,
                amount,
                health_after,
                fatal,
            } => {
                out.push(u8::from(*given));
                out.push(entity.kind());
                put_u32(out, entity.id());
                put_u32(out, *weapon);
                put_u32(out, *bone);
                put_f32(out, *amount);
                put_f32(out, *health_after);
                out.push(u8::from(*fatal));
            }
            Self::Death {
                killer,
                weapon,
                bone,
            } => {
                out.push(killer.kind());
                put_u32(out, killer.id());
                put_u32(out, *weapon);
                put_u32(out, *bone);
            }
            Self::Decision {
                decision,
                entity,
                weapon,
                value,
                code,
            } => {
                out.extend_from_slice(&decision.to_le_bytes());
                out.push(entity.kind());
                put_u32(out, entity.id());
                put_u32(out, *weapon);
                put_f32(out, *value);
                put_u32(out, *code);
            }
        }
    }
}

/// A batch's header fields (`docs/telemetry.md`, section 2).
pub(crate) struct Header {
    pub server: [u8; 16],
    pub session: [u8; 16],
    pub sequence: u32,
    pub build: u32,
    /// The PC's clock at the session's start (Unix ms).
    pub joined_unix_ms: u64,
}

/// A batch, uncompressed: records timed in session milliseconds, in time order.
pub(crate) fn batch(header: &Header, records: &[(u64, Record)]) -> Vec<u8> {
    let base = records.first().map_or(0, |(at, _)| *at);
    let mut players: Vec<PlayerId> = records.iter().filter_map(|(_, r)| r.players()).collect();
    players.sort();
    players.dedup();
    // The server tells the game no accounts yet: players are listed without one.
    players.clear();
    let mut out = Vec::with_capacity(HEADER_BYTES + records.len() * RECORD_BYTES);
    out.extend_from_slice(b"RVTM");
    out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&header.server);
    out.extend_from_slice(&header.session);
    out.extend_from_slice(&header.sequence.to_le_bytes());
    out.extend_from_slice(&header.build.to_le_bytes());
    out.extend_from_slice(&(header.joined_unix_ms + base).to_le_bytes());
    out.extend_from_slice(&base.to_le_bytes());
    out.extend_from_slice(&(records.len() as u32).to_le_bytes());
    out.extend_from_slice(&(players.len() as u16).to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    for (at, record) in records {
        record.write((at - base) as u32, &mut out);
    }
    out
}

/// A random version 4 UUID.
pub(super) fn uuid() -> [u8; 16] {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        bytes[..8].copy_from_slice(&(clock_unix_ms()).to_le_bytes());
    }
    bytes[UUID_VERSION_BYTE] = (bytes[UUID_VERSION_BYTE] & UUID_VERSION_KEPT) | UUID_VERSION_4;
    bytes[UUID_VARIANT_BYTE] =
        (bytes[UUID_VARIANT_BYTE] & UUID_VARIANT_KEPT) | UUID_VARIANT_RFC_4122;
    bytes
}

pub(super) fn clock_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A UUID's 16 bytes from its text.
pub(crate) fn parse_uuid(text: &str) -> Option<[u8; 16]> {
    let hex: String = text.chars().filter(|c| *c != '-').collect();
    if hex.len() != UUID_DIGITS {
        return None;
    }
    let mut out = [0u8; 16];
    hex::decode_to_slice(hex, &mut out).ok()?;
    (out != [0; 16]).then_some(out)
}
