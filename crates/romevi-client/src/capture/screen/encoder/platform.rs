// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Media Foundation's functions, from `mfplat.dll` as Windows has it: loaded by name, never
//! linked, so the framework still loads on a Windows without Media Foundation (an N edition
//! without its media features), where a screen recording is then refused. Started once for the
//! process and never stopped (the game ends with it).

use std::sync::OnceLock;

use windows::Win32::Foundation::FreeLibrary;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFMediaBuffer, IMFMediaType, IMFSample, MF_VERSION, MFSTARTUP_LITE,
    MFT_REGISTER_TYPE_INFO,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{GUID, HRESULT, s, w};

type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type EnumEx = unsafe extern "system" fn(
    GUID,
    u32,
    *const MFT_REGISTER_TYPE_INFO,
    *const MFT_REGISTER_TYPE_INFO,
    *mut *mut Option<IMFActivate>,
    *mut u32,
) -> HRESULT;
type CreateMediaType = unsafe extern "system" fn(*mut Option<IMFMediaType>) -> HRESULT;
type CreateSample = unsafe extern "system" fn(*mut Option<IMFSample>) -> HRESULT;
type CreateMemoryBuffer = unsafe extern "system" fn(u32, *mut Option<IMFMediaBuffer>) -> HRESULT;
type Proc = unsafe extern "system" fn() -> isize;

/// The Media Foundation functions a screen recording needs (documented in Microsoft's Media
/// Foundation reference: `MFTEnumEx`, `MFCreateMediaType`, `MFCreateSample`,
/// `MFCreateMemoryBuffer`).
pub(in crate::capture::screen) struct Platform {
    pub enum_ex: EnumEx,
    create_media_type: CreateMediaType,
    create_sample: CreateSample,
    create_memory_buffer: CreateMemoryBuffer,
}

static PLATFORM: OnceLock<Option<Platform>> = OnceLock::new();

/// Media Foundation, started on first use; none on a Windows without it.
pub(in crate::capture::screen) fn platform() -> Option<&'static Platform> {
    PLATFORM.get_or_init(load).as_ref()
}

fn load() -> Option<Platform> {
    // SAFETY: a system library by name, from System32 only; each function is looked up by its
    // documented name and given its documented signature.
    unsafe {
        let library = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let find = |name| GetProcAddress(library, name);
        let found = (|| {
            let startup = std::mem::transmute::<Proc, Startup>(find(s!("MFStartup"))?);
            let platform = Platform {
                enum_ex: std::mem::transmute::<Proc, EnumEx>(find(s!("MFTEnumEx"))?),
                create_media_type: std::mem::transmute::<Proc, CreateMediaType>(find(s!(
                    "MFCreateMediaType"
                ))?),
                create_sample: std::mem::transmute::<Proc, CreateSample>(find(s!(
                    "MFCreateSample"
                ))?),
                create_memory_buffer: std::mem::transmute::<Proc, CreateMemoryBuffer>(find(s!(
                    "MFCreateMemoryBuffer"
                ))?),
            };
            startup(MF_VERSION, MFSTARTUP_LITE).ok().ok()?;
            Some(platform)
        })();
        if found.is_none() {
            let _ = FreeLibrary(library);
        }
        found
    }
}

/// What a constructor that gave nothing is taken as.
fn nothing() -> windows::core::Error {
    windows::core::Error::from_hresult(HRESULT(-1))
}

impl Platform {
    pub(in crate::capture::screen) fn media_type(&self) -> windows::core::Result<IMFMediaType> {
        let mut made = None;
        // SAFETY: an out pointer to an empty interface slot.
        unsafe { (self.create_media_type)(&mut made).ok()? };
        made.ok_or_else(nothing)
    }

    pub(super) fn sample(&self) -> windows::core::Result<IMFSample> {
        let mut made = None;
        // SAFETY: as above.
        unsafe { (self.create_sample)(&mut made).ok()? };
        made.ok_or_else(nothing)
    }

    pub(super) fn buffer(&self, bytes: u32) -> windows::core::Result<IMFMediaBuffer> {
        let mut made = None;
        // SAFETY: as above.
        unsafe { (self.create_memory_buffer)(bytes, &mut made).ok()? };
        made.ok_or_else(nothing)
    }
}
