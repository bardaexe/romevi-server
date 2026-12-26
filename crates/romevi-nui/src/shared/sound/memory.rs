// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pages' rings in memory the game and the host share: the game makes it for a recording of the
//! game with sound and hands the host its handle ([`crate::ipc::ToHost::Sound`]). It has no name, so
//! nothing else can open it.

use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    PAGE_READWRITE, UnmapViewOfFile,
};
use windows::core::PCWSTR;

use super::Lanes;

/// All the rings.
const SIZE: usize = size_of::<Lanes>();

pub struct Memory {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

// SAFETY: the view is one address for the whole process and holds atomics alone; it and the handle
// are let go once, by the last owner.
unsafe impl Send for Memory {}
// SAFETY: as above.
unsafe impl Sync for Memory {}

impl Memory {
    /// Memory with empty rings (the game).
    pub fn create() -> std::io::Result<Self> {
        // SAFETY: memory of the paging file's, without a name, of a fixed size; Windows gives it as
        // zeros, which are empty rings.
        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                SIZE as u32,
                PCWSTR::null(),
            )
        }
        .map_err(std::io::Error::other)?;
        Self::map(handle)
    }

    /// The memory the game handed this host, by its handle's number. It is this one's to close.
    pub fn from_handle(handle: u64) -> std::io::Result<Self> {
        Self::map(HANDLE(handle as usize as *mut std::ffi::c_void))
    }

    fn map(handle: HANDLE) -> std::io::Result<Self> {
        // SAFETY: maps the size both sides make it with; a section that is smaller fails here.
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, SIZE) };
        if view.Value.is_null() {
            let error = std::io::Error::last_os_error();
            // SAFETY: the handle is ours and not used again.
            let _ = unsafe { CloseHandle(handle) };
            return Err(error);
        }
        Ok(Self { handle, view })
    }

    /// Its handle, to hand to the host.
    pub fn handle(&self) -> HANDLE {
        self.handle
    }

    pub fn lanes(&self) -> &Lanes {
        // SAFETY: `SIZE` bytes mapped for as long as this lives, page-aligned, atomics alone: any
        // bytes the other side leaves there are values.
        unsafe { &*self.view.Value.cast::<Lanes>() }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: made by `map`, let go once.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Reader;
    use super::*;
    use windows::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle};
    use windows::Win32::System::Threading::GetCurrentProcess;

    #[test]
    fn what_one_side_writes_the_other_reads() {
        let game = Memory::create().unwrap();
        let mut theirs = HANDLE::default();
        // SAFETY: a handle of this process, copied for the other side, which closes it.
        unsafe {
            let here = GetCurrentProcess();
            DuplicateHandle(
                here,
                game.handle(),
                here,
                &mut theirs,
                0,
                false,
                DUPLICATE_SAME_ACCESS,
            )
            .unwrap();
        }
        let host = Memory::from_handle(theirs.0 as usize as u64).unwrap();
        let mut reader = Reader::new(&game.lanes().rings[3]);
        host.lanes().rings[3].write_stereo(5, &[0.25, -0.25]);
        let mut heard = Vec::new();
        reader.drain(&game.lanes().rings[3], |at, stereo| {
            heard.push((at, stereo.to_vec()));
        });
        assert_eq!(heard, [(5, vec![0.25, -0.25])]);
    }
}
