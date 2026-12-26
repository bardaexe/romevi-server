// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Windows' own H.264 encoder, a Media Foundation transform, written from Microsoft's Media
//! Foundation documentation ("H.264 Video Encoder", "Basic MFT Processing Model", `ICodecAPI`).
//!
//! The first synchronous encoder Windows lists for NV12 in and H.264 out (`MFTEnumEx`, sorted
//! as Windows prefers) is used, on the recording's own thread, in the processor's memory:
//! Baseline profile (no B frames, so frames come out in the order they go in), constant
//! bitrate, low latency, a key frame every [`KEY_EVERY_SECONDS`], and a rate-control buffer
//! small enough that no frame outgrows a part of the capture stream ([`BUFFER_BITS`]).
//!
//! Needs an in-game check: that the encoder is found and starts on Windows 10 and 11 (Intel,
//! AMD and NVIDIA), and that Wine or Proton without one fall back to Motion JPEG with its reason.

use std::mem::ManuallyDrop;

use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Variant::{
    VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BOOL, VT_UI4,
};
use windows::core::{GUID, Interface};

use super::platform::{Platform, platform};
use romevi_session::screen::{TIMESCALE, Video};

/// Seconds between key frames: a recording cut off, or played from a point, starts there.
const KEY_EVERY_SECONDS: u32 = 2;
/// The rate-control buffer's size, in bits: what one frame can be at most. Well under a
/// capture stream's part (`romevi_session::record::PART_MAX`), with room for the fragment's
/// boxes.
const BUFFER_BITS: u32 = (romevi_session::record::PART_MAX as u32 / 2) * 8;
/// Media Foundation's time unit: 100 nanoseconds, ten million a second.
const MF_UNITS_A_SECOND: u64 = 10_000_000;
/// Bits a kbit.
const BITS_A_KBIT: u32 = 1000;
/// The flags `MFTEnumEx` lists with: synchronous transforms in this process, in Windows' order.
const ENUM_FLAGS: MFT_ENUM_FLAG = MFT_ENUM_FLAG(
    MFT_ENUM_FLAG_SYNCMFT.0 | MFT_ENUM_FLAG_LOCALMFT.0 | MFT_ENUM_FLAG_SORTANDFILTER.0,
);

/// COM on the encoder's thread, while the encoder lives: stopped when it goes, if it started it.
pub(super) struct Com(bool);

impl Com {
    fn start() -> Self {
        // SAFETY: COM for this thread, stopped when this goes.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: started by `start` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Windows' H.264 encoder, started. Its fields go in their order: the transform before COM.
pub(super) struct Encoder {
    pub(super) platform: &'static Platform,
    pub(super) transform: IMFTransform,
    pub(super) header: Option<Vec<u8>>,
    /// Bytes an output sample needs, when the encoder does not give its own.
    pub(super) output_bytes: Option<u32>,
    /// A frame's length, in Media Foundation's units.
    pub(super) frame_units: i64,
    _com: Com,
}

impl Encoder {
    /// The encoder for a `width` by `height` picture at `video`'s rate, or what went wrong.
    pub(super) fn new(width: u32, height: u32, video: Video) -> Result<Self, String> {
        let com = Com::start();
        let platform = platform().ok_or("Windows has no Media Foundation")?;
        let transform = find(platform)?;
        let text = |error: windows::core::Error| error.message();
        configure(&transform, video).map_err(text)?;
        set_types(platform, &transform, (width, height), video).map_err(text)?;
        // SAFETY: plain calls on the encoder made above.
        let (header, info) = unsafe {
            let header = transform
                .GetOutputCurrentType(0)
                .ok()
                .and_then(|current| blob(&current, &MF_MT_MPEG_SEQUENCE_HEADER));
            let info = transform.GetOutputStreamInfo(0).map_err(text)?;
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .map_err(text)?;
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .map_err(text)?;
            (header, info)
        };
        let provides =
            MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0;
        let frame_units = (MF_UNITS_A_SECOND / u64::from(video.fps.max(1))) as i64;
        Ok(Self {
            platform,
            transform,
            header,
            output_bytes: (info.dwFlags & provides as u32 == 0).then_some(info.cbSize.max(1)),
            frame_units,
            _com: com,
        })
    }
}

/// The first encoder Windows lists that starts.
fn find(platform: &Platform) -> Result<IMFTransform, String> {
    let input = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_NV12,
    };
    let output = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };
    let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY: the documented call, with out pointers for the list and its length.
    unsafe {
        (platform.enum_ex)(
            MFT_CATEGORY_VIDEO_ENCODER,
            ENUM_FLAGS.0 as u32,
            &input,
            &output,
            &mut list,
            &mut count,
        )
        .ok()
        .map_err(|error| error.message())?;
    }
    if list.is_null() {
        return Err("Windows lists no H.264 encoder".to_owned());
    }
    // SAFETY: `count` activation objects Windows allocated; each is taken (and released) once,
    // then the list is freed as `MFTEnumEx` says.
    let found = unsafe {
        let activates: Vec<Option<IMFActivate>> =
            (0..count as usize).map(|at| list.add(at).read()).collect();
        CoTaskMemFree(Some(list.cast()));
        activates
            .iter()
            .flatten()
            .find_map(|activate| activate.ActivateObject::<IMFTransform>().ok())
    };
    found.ok_or_else(|| "no H.264 encoder Windows lists would start".to_owned())
}

/// A whole-number `VARIANT` (`VT_UI4`), or a yes (`VT_BOOL`).
fn variant(number: Option<u32>) -> VARIANT {
    let (kind, value) = match number {
        Some(number) => (VT_UI4, VARIANT_0_0_0 { ulVal: number }),
        None => (
            VT_BOOL,
            VARIANT_0_0_0 {
                boolVal: VARIANT_BOOL::from(true),
            },
        ),
    };
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                vt: kind,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: value,
            }),
        },
    }
}

/// The encoder's rate control, set before its types (as the encoder's documentation asks). An
/// encoder without `ICodecAPI`, or one that refuses a setting, keeps its own.
fn configure(transform: &IMFTransform, video: Video) -> windows::core::Result<()> {
    let Ok(codec) = transform.cast::<ICodecAPI>() else {
        return Ok(());
    };
    let settings = [
        (
            CODECAPI_AVEncCommonRateControlMode,
            Some(eAVEncCommonRateControlMode_CBR.0 as u32),
        ),
        (
            CODECAPI_AVEncCommonMeanBitRate,
            Some(video.kbps * BITS_A_KBIT),
        ),
        (CODECAPI_AVEncCommonBufferSize, Some(BUFFER_BITS)),
        (
            CODECAPI_AVEncMPVGOPSize,
            Some(video.fps * KEY_EVERY_SECONDS),
        ),
        (CODECAPI_AVLowLatencyMode, None),
    ];
    for (setting, value) in settings {
        let value = variant(value);
        // SAFETY: a documented setting and a value of its documented type.
        if let Err(error) = unsafe { codec.SetValue(&setting, &value) } {
            tracing::info!(
                "capture: the encoder kept its own {setting:?}: {}",
                error.message()
            );
        }
    }
    Ok(())
}

/// The encoder's output type (H.264) and input type (NV12), in that order, as it asks.
fn set_types(
    platform: &Platform,
    transform: &IMFTransform,
    (width, height): (u32, u32),
    video: Video,
) -> windows::core::Result<()> {
    let size = (u64::from(width) << 32) | u64::from(height);
    let rate = (u64::from(video.fps) << 32) | 1;
    let square = (1u64 << 32) | 1;
    let common = |kind: &GUID| -> windows::core::Result<IMFMediaType> {
        let made = platform.media_type()?;
        // SAFETY: plain attribute calls on a media type this owns.
        unsafe {
            made.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            made.SetGUID(&MF_MT_SUBTYPE, kind)?;
            made.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            made.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
            made.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, square)?;
            made.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        }
        Ok(made)
    };
    let output = common(&MFVideoFormat_H264)?;
    let input = common(&MFVideoFormat_NV12)?;
    // SAFETY: as above, then the documented order of the types on the encoder.
    unsafe {
        output.SetUINT32(&MF_MT_AVG_BITRATE, video.kbps * BITS_A_KBIT)?;
        output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32)?;
        transform.SetOutputType(0, &output, 0)?;
        transform.SetInputType(0, &input, 0)?;
    }
    Ok(())
}

/// The blob `key` of `media_type`, if it has one.
fn blob(media_type: &IMFMediaType, key: &GUID) -> Option<Vec<u8>> {
    // SAFETY: the blob read into a buffer of the size the media type says.
    unsafe {
        let size = media_type.GetBlobSize(key).ok()?;
        let mut bytes = vec![0u8; size as usize];
        media_type.GetBlob(key, &mut bytes, None).ok()?;
        Some(bytes)
    }
}

/// Ticks of `TIMESCALE` as Media Foundation's units, and back.
pub(super) fn units_of(ticks: u64) -> i64 {
    i64::try_from(u128::from(ticks) * u128::from(MF_UNITS_A_SECOND) / u128::from(TIMESCALE))
        .unwrap_or(i64::MAX)
}
pub(super) fn ticks_of(units: i64) -> u64 {
    let units = u128::from(u64::try_from(units).unwrap_or(0));
    u64::try_from(units * u128::from(TIMESCALE) / u128::from(MF_UNITS_A_SECOND)).unwrap_or(u64::MAX)
}
