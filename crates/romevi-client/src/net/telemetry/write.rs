// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A batch written in the portal's format (`romevi-portal` `docs/telemetry.md`).

use std::time::{SystemTime, UNIX_EPOCH};

use romevi_session::PlayerId;

use crate::platform::telemetry::{Entity, Record};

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

    fn write(&self, t: u32, out: &mut Vec<u8>) {
        let f = |out: &mut Vec<u8>, v: f32| out.extend_from_slice(&v.to_le_bytes());
        let v3 = |out: &mut Vec<u8>, v: [f32; 3]| {
            v.iter()
                .for_each(|c| out.extend_from_slice(&c.to_le_bytes()))
        };
        let u32_ = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
        let kind = match self {
            Self::Position { .. } => 1,
            Self::Action { .. } => 2,
            Self::Shot { .. } => 3,
            Self::Hit { .. } => 4,
            Self::Damage { .. } => 5,
            Self::Death { .. } => 6,
            Self::Decision { .. } => 7,
        };
        out.push(kind);
        u32_(out, t);
        match self {
            Self::Position { at, heading } => {
                v3(out, *at);
                f(out, *heading);
            }
            Self::Action {
                action,
                weapon,
                entity,
                arg,
            } => {
                out.extend_from_slice(&action.to_le_bytes());
                u32_(out, *weapon);
                out.push(entity.kind());
                u32_(out, entity.id());
                out.extend_from_slice(&arg.to_le_bytes());
            }
            Self::Shot {
                weapon,
                origin,
                direction,
            } => {
                u32_(out, *weapon);
                v3(out, *origin);
                v3(out, *direction);
            }
            Self::Hit {
                entity,
                weapon,
                bone,
                distance,
            } => {
                out.push(entity.kind());
                u32_(out, entity.id());
                u32_(out, *weapon);
                u32_(out, *bone);
                f(out, *distance);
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
                u32_(out, entity.id());
                u32_(out, *weapon);
                u32_(out, *bone);
                f(out, *amount);
                f(out, *health_after);
                out.push(u8::from(*fatal));
            }
            Self::Death {
                killer,
                weapon,
                bone,
            } => {
                out.push(killer.kind());
                u32_(out, killer.id());
                u32_(out, *weapon);
                u32_(out, *bone);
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
                u32_(out, entity.id());
                u32_(out, *weapon);
                f(out, *value);
                u32_(out, *code);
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
    let mut out = Vec::with_capacity(72 + records.len() * 24);
    out.extend_from_slice(b"RVTM");
    out.extend_from_slice(&[1, 0, 0, 0]);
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
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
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
    if hex.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    hex::decode_to_slice(hex, &mut out).ok()?;
    (out != [0; 16]).then_some(out)
}
