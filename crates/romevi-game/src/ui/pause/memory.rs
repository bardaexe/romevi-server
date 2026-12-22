// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading the game's memory by address, behind a trait so what reads it can be tested on
//! made-up memory.

use crate::image::{Image, LOWEST_ADDRESS};

/// Memory that is read by address. A read outside it answers nothing.
pub trait Memory {
    /// Read `out.len()` bytes at `at`; false when any of them cannot be read.
    fn bytes(&self, at: u64, out: &mut [u8]) -> bool;

    fn u8(&self, at: u64) -> Option<u8> {
        let mut out = [0];
        self.bytes(at, &mut out).then_some(out[0])
    }

    fn u16(&self, at: u64) -> Option<u16> {
        let mut out = [0; 2];
        self.bytes(at, &mut out).then(|| u16::from_le_bytes(out))
    }

    fn u32(&self, at: u64) -> Option<u32> {
        let mut out = [0; 4];
        self.bytes(at, &mut out).then(|| u32::from_le_bytes(out))
    }

    fn u64(&self, at: u64) -> Option<u64> {
        let mut out = [0; 8];
        self.bytes(at, &mut out).then(|| u64::from_le_bytes(out))
    }

    /// The pointer at `at`, when it could be one: an aligned address something can be mapped at.
    fn pointer(&self, at: u64) -> Option<u64> {
        self.u64(at)
            .filter(|&pointer| pointer >= LOWEST_ADDRESS && pointer.is_multiple_of(8))
    }
}

impl Memory for Image {
    fn bytes(&self, at: u64, out: &mut [u8]) -> bool {
        self.read_into(at, out)
    }
}

/// Made-up memory for the tests: what was written to it and nothing else can be read.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Made(std::collections::BTreeMap<u64, u8>);

#[cfg(test)]
impl Made {
    pub fn put(&mut self, at: u64, bytes: &[u8]) {
        for (index, byte) in bytes.iter().enumerate() {
            self.0.insert(at + index as u64, *byte);
        }
    }

    pub fn put_u16(&mut self, at: u64, value: u16) {
        self.put(at, &value.to_le_bytes());
    }

    pub fn put_u32(&mut self, at: u64, value: u32) {
        self.put(at, &value.to_le_bytes());
    }

    pub fn put_u64(&mut self, at: u64, value: u64) {
        self.put(at, &value.to_le_bytes());
    }
}

#[cfg(test)]
impl Memory for Made {
    fn bytes(&self, at: u64, out: &mut [u8]) -> bool {
        out.iter_mut().enumerate().all(|(index, byte)| {
            self.0
                .get(&(at + index as u64))
                .map(|found| *byte = *found)
                .is_some()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_there_is_read() {
        let mut memory = Made::default();
        memory.put_u64(0x20000, 0x30000);
        memory.put_u64(0x20008, 0x30001);
        memory.put_u64(0x20010, 0x100);
        assert_eq!(memory.u32(0x20000), Some(0x30000));
        assert_eq!(memory.pointer(0x20000), Some(0x30000));
        assert_eq!(memory.pointer(0x20008), None, "not aligned");
        assert_eq!(memory.pointer(0x20010), None, "nothing is mapped so low");
        assert_eq!(memory.u64(0x20014), None, "half of it is missing");
    }
}
