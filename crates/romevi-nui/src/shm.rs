//! The picture, in memory the host and the game share.
//!
//! One writer (the host), one reader (the game). The header's sequence is odd while the host
//! writes and changes with every picture, so the reader never shows half a picture: it reads,
//! then checks the sequence did not move.
//!
//! Pixels are BGRA, 8 bits each, colour premultiplied by alpha, rows top to bottom.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    PAGE_READWRITE, UnmapViewOfFile,
};
use windows::core::PCWSTR;

/// The largest picture: 4K.
pub const MAX_WIDTH: u32 = 3840;
pub const MAX_HEIGHT: u32 = 2160;
const MAGIC: u32 = 0x4955_4e52; // "RNUI"
const HEADER: usize = 64;
const CAPACITY: usize = MAX_WIDTH as usize * MAX_HEIGHT as usize * 4;

#[repr(C)]
struct Header {
    magic: AtomicU32,
    width: AtomicU32,
    height: AtomicU32,
    /// 1 when the picture has anything to show (a pixel that is not fully transparent).
    visible: AtomicU32,
    sequence: AtomicU64,
}

pub struct Shared {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

// SAFETY: the mapping is plain memory, reached only through atomics and the sequence protocol.
unsafe impl Send for Shared {}

/// A picture read from the memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub sequence: u64,
    pub visible: bool,
}

impl Shared {
    /// Make the memory (the game does, before it starts the host). It has no name: the host
    /// is handed it when it starts ([`crate::launch`]), and nothing else can open it.
    pub fn create() -> std::io::Result<Self> {
        let size = (HEADER + CAPACITY) as u64;
        // SAFETY: a pagefile-backed mapping of a fixed size, without a name.
        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                (size >> 32) as u32,
                size as u32,
                PCWSTR::null(),
            )
        }
        .map_err(std::io::Error::other)?;
        let shared = Self::map(handle)?;
        shared.header().magic.store(MAGIC, Ordering::Release);
        Ok(shared)
    }

    /// The memory's handle, to hand to the host.
    pub fn handle(&self) -> HANDLE {
        self.handle
    }

    /// The memory the game handed this host, by its handle's number.
    pub fn from_handle(handle: usize) -> std::io::Result<Self> {
        let handle = HANDLE(handle as *mut std::ffi::c_void);
        let shared = Self::map(handle)?;
        if shared.header().magic.load(Ordering::Acquire) != MAGIC {
            return Err(std::io::Error::other("not a NUI picture"));
        }
        Ok(shared)
    }

    fn map(handle: HANDLE) -> std::io::Result<Self> {
        // SAFETY: maps the whole section the handle names; unmapped in Drop.
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, HEADER + CAPACITY) };
        if view.Value.is_null() {
            let error = std::io::Error::last_os_error();
            // SAFETY: the handle is ours and not used again.
            let _ = unsafe { CloseHandle(handle) };
            return Err(error);
        }
        Ok(Self { handle, view })
    }

    fn header(&self) -> &Header {
        // SAFETY: the view is at least HEADER bytes, page-aligned, zero-initialised by the
        // system, and Header is atomics only.
        unsafe { &*self.view.Value.cast::<Header>() }
    }

    fn pixels(&self) -> *mut u8 {
        // SAFETY: HEADER is inside the view.
        unsafe { self.view.Value.cast::<u8>().add(HEADER) }
    }

    /// Publish a picture (the host). `bgra` is `width * height * 4` bytes.
    pub fn write(&self, width: u32, height: u32, visible: bool, bgra: &[u8]) -> bool {
        let length = width as usize * height as usize * 4;
        if width == 0 || width > MAX_WIDTH || height == 0 || height > MAX_HEIGHT {
            return false;
        }
        if bgra.len() != length {
            return false;
        }
        let header = self.header();
        let sequence = header.sequence.load(Ordering::Acquire) | 1;
        header.sequence.store(sequence, Ordering::Release);
        // SAFETY: length <= CAPACITY by the bounds above; the reader copes with torn reads
        // through the sequence.
        unsafe { std::ptr::copy_nonoverlapping(bgra.as_ptr(), self.pixels(), length) };
        header.width.store(width, Ordering::Release);
        header.height.store(height, Ordering::Release);
        header.visible.store(u32::from(visible), Ordering::Release);
        header
            .sequence
            .store(sequence.wrapping_add(1), Ordering::Release);
        true
    }

    /// The picture's state now, without its pixels. `None` while it is being written or
    /// before the first.
    pub fn peek(&self) -> Option<Picture> {
        let header = self.header();
        let sequence = header.sequence.load(Ordering::Acquire);
        if sequence == 0 || sequence & 1 == 1 {
            return None;
        }
        let picture = Picture {
            width: header.width.load(Ordering::Acquire),
            height: header.height.load(Ordering::Acquire),
            sequence,
            visible: header.visible.load(Ordering::Acquire) != 0,
        };
        let sane = picture.width > 0
            && picture.width <= MAX_WIDTH
            && picture.height > 0
            && picture.height <= MAX_HEIGHT;
        (sane && header.sequence.load(Ordering::Acquire) == sequence).then_some(picture)
    }

    /// Copy the picture into `output` (the game). `None` when there is none, it does not fit,
    /// or the host wrote while this read: ask again next frame.
    pub fn read(&self, output: &mut [u8]) -> Option<Picture> {
        let picture = self.peek()?;
        let length = picture.width as usize * picture.height as usize * 4;
        if output.len() < length {
            return None;
        }
        // SAFETY: length <= CAPACITY; a torn copy is discarded by the check below.
        unsafe { std::ptr::copy_nonoverlapping(self.pixels(), output.as_mut_ptr(), length) };
        (self.header().sequence.load(Ordering::Acquire) == picture.sequence).then_some(picture)
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: the view and handle are ours and not used again.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_written_by_one_side_is_read_whole_by_the_other() {
        use windows::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle};
        use windows::Win32::System::Threading::GetCurrentProcess;
        let game = Shared::create().unwrap();
        // The host's handle, as the game hands it over.
        let mut handed = HANDLE::default();
        // SAFETY: duplicates a handle of this process into this process.
        unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                game.handle(),
                GetCurrentProcess(),
                &mut handed,
                0,
                false,
                DUPLICATE_SAME_ACCESS,
            )
        }
        .unwrap();
        let host = Shared::from_handle(handed.0 as usize).unwrap();
        let mut buffer = vec![0u8; 4 * 4 * 4];
        assert!(game.peek().is_none() && game.read(&mut buffer).is_none());
        let pixels: Vec<u8> = (0..2 * 3 * 4).collect();
        assert!(host.write(2, 3, true, &pixels));
        let picture = game.read(&mut buffer).unwrap();
        assert_eq!(
            (picture.width, picture.height, picture.visible),
            (2, 3, true)
        );
        assert_eq!(&buffer[..pixels.len()], pixels.as_slice());
        // Unchanged until the host writes again.
        assert_eq!(game.peek().unwrap().sequence, picture.sequence);
        assert!(host.write(1, 1, false, &[0; 4]));
        let next = game.peek().unwrap();
        assert!(next.sequence != picture.sequence && !next.visible);
        // Refused: the wrong length, no size, too large, a buffer too small.
        assert!(!host.write(2, 2, true, &[0; 4]));
        assert!(!host.write(0, 1, true, &[]));
        assert!(!host.write(MAX_WIDTH + 1, 1, true, &[]));
        assert!(host.write(4, 4, true, &[9; 64]));
        assert!(game.read(&mut buffer[..8]).is_none());
        assert!(Shared::from_handle(0).is_err());
    }
}
