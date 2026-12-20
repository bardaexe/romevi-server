// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The memory one native call is given.
//!
//! Everything ROME VI makes for a call (its argument and result cells, the strings it hands
//! the native, the buffers the native writes into) is taken from one [`Scratch`] of a fixed
//! size, and the whole of it is given back when the call ends ([`super::Call`] resets it when
//! it is dropped). Nothing is kept from one call to the next, so the memory natives use does
//! not grow over a session: the ten-millionth call has the same room as the first.
//!
//! The size is set for the largest call the table allows ([`SCRATCH_BYTES`], checked against
//! every native by a test), so running out means a bug in ROME VI, not a script asking too
//! much. In the game the arena is a region of its own that ends at a page nothing can read or
//! write (`romevi_game::memory::Arena`): a native that writes past the end of the last buffer
//! faults there, and the call's guard catches it.

use std::ptr::NonNull;

/// Every block is aligned to this: the game's vector stores need 16 bytes.
pub const ALIGN: usize = 16;

/// Room for the largest call the table allows: every string at its longest, every pointer
/// parameter a buffer, the argument and result cells. A test checks every native against it.
pub const SCRATCH_BYTES: usize = 64 * 1024;

/// A call needed more scratch memory than there was. Never expected: see [`SCRATCH_BYTES`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the call needed {needed} more bytes of native memory and {left} of {capacity} were left")]
pub struct Exhausted {
    pub needed: usize,
    pub left: usize,
    pub capacity: usize,
}

/// A bump arena of a fixed size, emptied after every call.
pub struct Scratch {
    base: NonNull<u8>,
    capacity: usize,
    used: usize,
    peak: usize,
    /// The memory, when the arena owns it ([`Scratch::heap`]).
    _owned: Option<Box<[u128]>>,
}

impl std::fmt::Debug for Scratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scratch")
            .field("capacity", &self.capacity)
            .field("used", &self.used)
            .field("peak", &self.peak)
            .finish_non_exhaustive()
    }
}

impl Scratch {
    /// An arena of `capacity` bytes (rounded up to [`ALIGN`]) on the heap, made once. The
    /// game uses [`Scratch::over`] a region with a guard page instead.
    pub fn heap(capacity: usize) -> Self {
        let mut owned = vec![0u128; capacity.div_ceil(ALIGN).max(1)].into_boxed_slice();
        let capacity = owned.len() * ALIGN;
        let base = NonNull::from(&mut owned[0]).cast::<u8>();
        Self {
            base,
            capacity,
            used: 0,
            peak: 0,
            _owned: Some(owned),
        }
    }

    /// An arena over `capacity` bytes at `base`.
    ///
    /// # Safety
    /// `base` is aligned to [`ALIGN`] and `capacity` bytes from it are readable and writable,
    /// used by nothing else, for as long as the arena lives.
    pub unsafe fn over(base: NonNull<u8>, capacity: usize) -> Self {
        assert_eq!(
            base.as_ptr() as usize % ALIGN,
            0,
            "scratch memory is aligned"
        );
        let capacity = capacity / ALIGN * ALIGN;
        // SAFETY: the caller's promise for the region.
        unsafe { base.as_ptr().write_bytes(0, capacity) };
        Self {
            base,
            capacity,
            used: 0,
            peak: 0,
            _owned: None,
        }
    }

    /// `bytes` zeroed bytes, aligned to [`ALIGN`], until the next [`Scratch::reset`].
    pub(crate) fn take(&mut self, bytes: usize) -> Result<NonNull<u8>, Exhausted> {
        let size = bytes.max(1).next_multiple_of(ALIGN);
        let left = self.capacity - self.used;
        if size > left {
            return Err(Exhausted {
                needed: size,
                left,
                capacity: self.capacity,
            });
        }
        // SAFETY: `used + size <= capacity`, inside the region the arena was given.
        let block = unsafe { self.base.add(self.used) };
        // A native may have written past what it was given last time: hand out zeros.
        // SAFETY: as above.
        unsafe { block.as_ptr().write_bytes(0, size) };
        self.used += size;
        self.peak = self.peak.max(self.used);
        Ok(block)
    }

    /// `bytes` zeroed bytes whose address is `residue` past an [`ALIGN`] boundary (a script
    /// object's placement), until the next [`Scratch::reset`]. A residue takes [`ALIGN`] more.
    pub(crate) fn take_at(
        &mut self,
        bytes: usize,
        residue: usize,
    ) -> Result<NonNull<u8>, Exhausted> {
        assert!(residue < ALIGN, "a residue is below the alignment");
        if residue == 0 {
            return self.take(bytes);
        }
        let block = self.take(bytes + ALIGN)?;
        // SAFETY: `residue < ALIGN`, and the block is `bytes + ALIGN` bytes long.
        Ok(unsafe { block.add(residue) })
    }

    /// Give everything back, wiped: what one call was handed, the next does not see.
    pub fn reset(&mut self) {
        // SAFETY: the first `used` bytes are the arena's.
        unsafe { self.base.as_ptr().write_bytes(0, self.used) };
        self.used = 0;
    }

    /// Bytes handed out since the last reset.
    pub fn used(&self) -> usize {
        self.used
    }

    /// The most bytes one call has used.
    pub fn peak(&self) -> usize {
        self.peak
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_aligned_zeroed_and_given_back() {
        let mut scratch = Scratch::heap(100);
        assert_eq!(scratch.capacity(), 112);
        let a = scratch.take(3).unwrap();
        let b = scratch.take(16).unwrap();
        assert_eq!(a.as_ptr() as usize % ALIGN, 0);
        assert_eq!(b.as_ptr() as usize - a.as_ptr() as usize, 16);
        // SAFETY: `b` is 16 bytes of the arena.
        unsafe { b.as_ptr().write_bytes(0xAA, 16) };
        assert_eq!(scratch.used(), 32);
        let error = scratch.take(81).unwrap_err();
        assert_eq!(
            error,
            Exhausted {
                needed: 96,
                left: 80,
                capacity: 112
            }
        );
        // Refused takes leave the arena as it was.
        assert_eq!(scratch.used(), 32);
        scratch.reset();
        assert_eq!((scratch.used(), scratch.peak()), (0, 32));
        let again = scratch.take(32).unwrap();
        assert_eq!(again, a);
        // SAFETY: 32 bytes of the arena, just handed out.
        let bytes = unsafe { std::slice::from_raw_parts(again.as_ptr(), 32) };
        assert!(bytes.iter().all(|byte| *byte == 0));
        assert!(scratch.take(80).is_ok());
        assert!(scratch.take(1).is_err());
    }

    #[test]
    fn a_block_at_a_residue_is_placed_zeroed_and_given_back() {
        let mut scratch = Scratch::heap(256);
        let first = scratch.take(16).unwrap();
        // SAFETY: 16 bytes of the arena.
        unsafe { first.as_ptr().write_bytes(0xAA, 16) };
        let placed = scratch.take_at(40, 8).unwrap();
        assert_eq!(placed.as_ptr() as usize % ALIGN, 8);
        assert_eq!(scratch.used(), 16 + (40 + ALIGN).next_multiple_of(ALIGN));
        // SAFETY: 40 bytes from the placed address are the block's.
        let bytes = unsafe { std::slice::from_raw_parts(placed.as_ptr(), 40) };
        assert!(bytes.iter().all(|byte| *byte == 0));
        let aligned = scratch.take_at(16, 0).unwrap();
        assert_eq!(aligned.as_ptr() as usize % ALIGN, 0);
        scratch.reset();
        assert_eq!(scratch.used(), 0);
        assert_eq!(scratch.take(16).unwrap(), first);
        assert!(scratch.take_at(256, 8).is_err());
        assert_eq!(
            scratch.used(),
            16,
            "a refused take leaves the arena as it was"
        );
    }
}
