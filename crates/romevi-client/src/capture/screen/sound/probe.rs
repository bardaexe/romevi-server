// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A spatial stream of our own, made for a moment to see its class and its objects' ([`tables`]). It
//! is never started and plays nothing.

use std::mem::ManuallyDrop;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::Audio::{
    AudioCategory_GameEffects, AudioObjectType, AudioObjectType_FrontLeft,
    AudioObjectType_FrontRight, DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator,
    ISpatialAudioClient, ISpatialAudioObjectRenderStream, MMDeviceEnumerator,
    SpatialAudioObjectRenderStreamActivationParams, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Threading::CreateEventW;
use windows::core::{Interface, Owned};

/// The method tables of the two classes, by address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Tables {
    pub stream: usize,
    pub object: usize,
}

/// A `PROPVARIANT` that holds a blob, laid out as Windows has it (`propidlbase.h`).
#[repr(C)]
struct BlobVariant {
    kind: u16,
    reserved: [u16; 3],
    size: u32,
    data: *const SpatialAudioObjectRenderStreamActivationParams,
}
/// `VT_BLOB`.
const BLOB: u16 = 65;

/// A stream, and the event Windows sets when it wants the next pass: that goes after the stream.
pub(super) struct Opened {
    pub stream: ISpatialAudioObjectRenderStream,
    #[cfg_attr(not(test), expect(dead_code, reason = "held for the stream"))]
    pub event: Owned<HANDLE>,
}

/// The classes this PC's outputs play spatial sound with: the default output's, or another's if that
/// one refuses. COM is started on this thread.
pub(super) fn tables() -> Result<Tables, String> {
    let mut why = "no output device".to_owned();
    for device in devices().map_err(|error| error.message())? {
        match tables_of(&device) {
            Ok(tables) => return Ok(tables),
            Err(error) => why = error.message(),
        }
    }
    Err(format!("no output of this PC plays spatial sound ({why})"))
}

/// This PC's outputs, the default one first.
pub(super) fn devices() -> windows::core::Result<Vec<IMMDevice>> {
    // SAFETY: plain calls on the enumerator made here.
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let default = all.GetDefaultAudioEndpoint(eRender, eConsole);
        let mut devices: Vec<IMMDevice> = default.into_iter().collect();
        let active = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for number in 0..active.GetCount()? {
            devices.extend(active.Item(number));
        }
        Ok(devices)
    }
}

fn tables_of(device: &IMMDevice) -> windows::core::Result<Tables> {
    let front = AudioObjectType(AudioObjectType_FrontLeft.0 | AudioObjectType_FrontRight.0);
    let opened = open(device, front)?;
    // SAFETY: an object of that stream's; both are alive while their first field, the address of
    // their class's table, is read.
    unsafe {
        let object = opened
            .stream
            .ActivateSpatialAudioObject(AudioObjectType_FrontLeft)?;
        Ok(Tables {
            stream: opened.stream.as_raw().cast::<usize>().read(),
            object: object.as_raw().cast::<usize>().read(),
        })
    }
}

/// A stream of static objects on `device` for the speakers of `mask`, made as the title makes its own.
pub(super) fn open(device: &IMMDevice, mask: AudioObjectType) -> windows::core::Result<Opened> {
    // SAFETY: the documented way to a spatial stream; the parameters and what they point to live
    // until it is made.
    unsafe {
        let client: ISpatialAudioClient = device.Activate(CLSCTX_INPROC_SERVER, None)?;
        let formats = client.GetSupportedAudioObjectFormatEnumerator()?;
        let event = Owned::new(CreateEventW(None, false, false, None)?);
        let params = SpatialAudioObjectRenderStreamActivationParams {
            ObjectFormat: formats.GetFormat(0)?,
            StaticObjectTypeMask: mask,
            MinDynamicObjectCount: 0,
            MaxDynamicObjectCount: 0,
            Category: AudioCategory_GameEffects,
            EventHandle: *event,
            NotifyObject: ManuallyDrop::new(None),
        };
        let variant = BlobVariant {
            kind: BLOB,
            reserved: [0; 3],
            size: size_of_val(&params) as u32,
            data: &raw const params,
        };
        let stream = client.ActivateSpatialAudioStream((&raw const variant).cast())?;
        Ok(Opened { stream, event })
    }
}
