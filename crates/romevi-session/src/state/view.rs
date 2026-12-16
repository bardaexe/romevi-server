// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server sends a game in answer: the players and the entities near it.

use super::MAX_VIEW_ENTITIES;
use super::delta::{read_sample, write_sample};
use super::entities::{read_entity, write_entity};
use super::packed::{Packed, Reader, Writer};
use super::sync::VIEW_TAG;
use crate::entity::{EntityId, PackedEntity};
use crate::{Error, PlayerId};
use std::collections::BTreeMap;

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
/// The entity count's size: a `u16` after the players.
const ENTITY_COUNT_BYTES: usize = 2;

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
        let mut bytes = self.encode_players(base);
        self.append_entities(&mut bytes, base);
        bytes
    }

    /// The view's bytes before its entities: the header, the players, and an entity count of
    /// 0. Its length is the room the players take; [`View::append_entities`] completes it, so a
    /// server measures and sends one encoding.
    pub fn encode_players(&self, base: Option<&Seen>) -> Vec<u8> {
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
        out.u16(0);
        out.0
    }

    /// Complete `bytes`, which [`View::encode_players`] gave for this view and `base`: the
    /// entities, and their count in its place.
    pub fn append_entities(&self, bytes: &mut Vec<u8>, base: Option<&Seen>) {
        let count_at = bytes.len().saturating_sub(ENTITY_COUNT_BYTES);
        let mut out = Writer(std::mem::take(bytes));
        let mut count = 0u16;
        for (id, entity) in self.entities.iter().take(MAX_VIEW_ENTITIES) {
            let before = base.and_then(|base| base.entities.get(id));
            let length = out.0.len();
            write_entity(&mut out, *id, entity.as_ref(), before);
            if out.0.len() > length {
                count += 1;
            }
        }
        out.0[count_at..count_at + ENTITY_COUNT_BYTES].copy_from_slice(&count.to_le_bytes());
        *bytes = out.0;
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
