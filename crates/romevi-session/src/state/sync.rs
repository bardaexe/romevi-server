// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game sends every 50 ms: its own player's state and its entities' reports.

use super::MAX_REPORTS;
use super::delta::{read_sample, write_sample};
use super::entities::{read_body, write_body};
use super::packed::{Packed, Reader, Writer};
use crate::Error;
use crate::entity::{EntityId, Report};

pub(super) const SYNC_TAG: u8 = b'S';
pub(super) const VIEW_TAG: u8 = b'V';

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
