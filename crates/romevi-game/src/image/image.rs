// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game executable as the runtime mapped it, and guarded access to its memory.

use std::sync::OnceLock;

use romevi_abi::HostV1;

/// BLAKE3 of the one original executable these offsets were taken from.
pub const SUPPORTED_BLAKE3: [u8; 32] = [
    0xb9, 0x9f, 0x87, 0x6b, 0x74, 0xd4, 0xa7, 0x7f, 0x03, 0xaf, 0x5f, 0x87, 0x82, 0x23, 0xb2, 0x7b,
    0xd6, 0x47, 0xb5, 0xc3, 0x5a, 0x79, 0xd5, 0xde, 0xcd, 0x9f, 0x71, 0x65, 0x04, 0x23, 0x9e, 0x93,
];
/// The mapped image must reach at least this far: the highest offsets used (the component table,
/// `hooks::sites::COMPONENTS`, 32 entity types of 0x238 bytes) are just below it. The supported
/// build maps 0xB06_D000 bytes.
pub const MIN_IMAGE_SIZE: u64 = 0xABC_4000;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("the game runtime's interface is not version 1")]
    Abi,
    #[error("this game build is not supported; ROME VI needs the build it was made for")]
    Unsupported,
    #[error("the game image is not mapped as expected")]
    Bounds,
    #[error("the game image was already attached")]
    Attached,
}

/// The mapped game and the runtime's functions, kept for the whole process.
#[derive(Clone, Copy)]
pub struct Image {
    pub base: u64,
    pub size: u64,
    host: HostV1,
}

static IMAGE: OnceLock<Image> = OnceLock::new();

impl Image {
    /// Check the runtime's table and the game build, then keep them. Call once, from attach.
    pub fn attach(host: &HostV1) -> Result<&'static Image, Error> {
        if host.version != romevi_abi::HOST_VERSION
            || host.size as usize != std::mem::size_of::<HostV1>()
        {
            return Err(Error::Abi);
        }
        if host.image_blake3 != SUPPORTED_BLAKE3 {
            return Err(Error::Unsupported);
        }
        if host.image_base == 0
            || host.image_size < MIN_IMAGE_SIZE
            || host.image_base.checked_add(host.image_size).is_none()
        {
            return Err(Error::Bounds);
        }
        let image = Image {
            base: host.image_base,
            size: host.image_size,
            host: *host,
        };
        IMAGE.set(image).map_err(|_| Error::Attached)?;
        Ok(IMAGE.get().expect("just set"))
    }

    /// The attached image, once [`Image::attach`] succeeded.
    pub fn get() -> Option<&'static Image> {
        IMAGE.get()
    }

    /// The address of `offset` in the game.
    pub fn at(&self, offset: u64) -> u64 {
        self.base + offset
    }

    /// Copy `N` bytes from `address`; `None` when any of them is not readable. Uses the runtime's
    /// guarded read, so a stale pointer can never crash the game.
    pub fn read<const N: usize>(&self, address: u64) -> Option<[u8; N]> {
        let mut bytes = [0u8; N];
        // SAFETY: the runtime's read checks the range and writes at most N bytes into ours.
        (unsafe { (self.host.read)(address, bytes.as_mut_ptr(), N) } == 1).then_some(bytes)
    }

    pub fn read_u64(&self, address: u64) -> Option<u64> {
        self.read::<8>(address).map(u64::from_le_bytes)
    }

    pub fn read_u32(&self, address: u64) -> Option<u32> {
        self.read::<4>(address).map(u32::from_le_bytes)
    }

    /// Read into a buffer of any length (up to the runtime's 1 MiB).
    pub fn read_into(&self, address: u64, out: &mut [u8]) -> bool {
        // SAFETY: as in `read`; `out` is ours and exactly `out.len()` bytes long.
        unsafe { (self.host.read)(address, out.as_mut_ptr(), out.len()) == 1 }
    }

    /// Whether the game is showing one of its own menus (bit 0), the map (1) or the weapon wheel (2).
    pub fn native_ui(&self) -> u32 {
        (self.host.native_ui)()
    }

    pub(crate) fn host(&self) -> &HostV1 {
        &self.host
    }
}

/// The lowest address anything is mapped at: Windows never maps the first 64 KiB.
pub const LOWEST_ADDRESS: u64 = 0x10000;
/// The game's heap as this believes it: user space above 64 KiB, below the 128 TiB top.
pub const HEAP: std::ops::Range<u64> = 0x1_0000..0x8000_0000_0000;
/// The low bits that are zero in a 16-byte aligned pointer.
const ALIGNED_16: u64 = 0xF;
/// [`plausible`] counts in 64 KiB units above [`LOWEST_ADDRESS`]: the shift to them, and how
/// many there are below the top of user space.
const UNIT_SHIFT: u32 = 16;
const USER_SPACE_UNITS: u64 = 0x7FFF_FFFF;

/// A plausible game heap pointer: 16-byte aligned and in user space above 64 KiB.
pub fn plausible(pointer: u64) -> bool {
    pointer & ALIGNED_16 == 0
        && (pointer.wrapping_sub(LOWEST_ADDRESS) >> UNIT_SHIFT) < USER_SPACE_UNITS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_aligned_user_space_pointers_are_plausible() {
        assert!(plausible(0x0000_0200_1234_5670));
        assert!(!plausible(0x0000_0200_1234_5678));
        assert!(!plausible(0x8000));
        assert!(!plausible(0xFFFF_8000_0000_0000));
    }
}
