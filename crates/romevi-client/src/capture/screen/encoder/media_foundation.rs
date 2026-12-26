// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Windows' own H.264 encoder, a Media Foundation transform, written from Microsoft's Media
//! Foundation documentation ("H.264 Video Encoder", "Basic MFT Processing Model", `ICodecAPI`).
//!
//! The synchronous encoders Windows lists for NV12 in and H.264 out (`MFTEnumEx`, sorted as
//! Windows prefers) are tried one after another, and the first that gives a picture is used, on
//! the recording's own thread, in the processor's memory. That is Windows' own software encoder:
//! the graphics cards' encoders are asynchronous and not listed so. It is set to Baseline profile (no B frames, so frames come out in the order they go in), constant
//! bitrate, low latency, a key frame every [`KEY_EVERY_SECONDS`], and a rate-control buffer
//! small enough that no frame outgrows a part of the capture stream ([`BUFFER_BITS`]).
//!
//! Tried on Windows 11 only. Where there is none (a Windows without its media features, a Wine without
//! one), the game's own Motion JPEG encoder records instead ([`super::fallback`]); one that hangs is
//! given up after a while.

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

use super::super::convert::Range;
use super::VideoEncoder;
use super::platform::{Platform, platform};
use super::stream::{Made, Stage};
use romevi_session::mp4::{Codec, Sample, Writer};
use romevi_session::screen::{TIMESCALE, Video};

/// Seconds between key frames: a recording cut off, or played from a point, starts there.
const KEY_EVERY_SECONDS: u32 = 2;
/// The rate-control buffer's size, in bits: what one frame can be at most. Well under a
/// capture stream's part (`romevi_session::record::PART_MAX`), with room for the fragment's
/// boxes.
const BUFFER_BITS: u32 = (romevi_session::record::PART_MAX as u32 / 2) * 8;
/// Media Foundation's time unit: 100 nanoseconds, ten million a second.
pub(in crate::capture::screen) const MF_UNITS_A_SECOND: u64 = 10_000_000;
/// The pictures an encoder is tried on before it records.
const TRIAL_PICTURES: u32 = 8;
/// Every byte of a grey NV12 picture.
const GREY: u8 = 128;
/// Bits a kbit.
const BITS_A_KBIT: u32 = 1000;
/// The flags `MFTEnumEx` lists with: synchronous transforms in this process, in Windows' order.
const ENUM_FLAGS: MFT_ENUM_FLAG = MFT_ENUM_FLAG(
    MFT_ENUM_FLAG_SYNCMFT.0 | MFT_ENUM_FLAG_LOCALMFT.0 | MFT_ENUM_FLAG_SORTANDFILTER.0,
);

/// COM on the encoder's thread, while the encoder lives: stopped when it goes, if it started it.
pub(in crate::capture::screen) struct Com(bool);

impl Com {
    pub(in crate::capture::screen) fn start() -> Self {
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
    stage: Stage,
    header: Option<Vec<u8>>,
    /// A frame's length, in Media Foundation's units.
    frame_units: i64,
    com: Option<Com>,
}

impl Encoder {
    /// The first encoder Windows lists that starts and gives something for pictures of its own
    /// ([`prove`]), for a `width` by `height` picture at `video`'s rate; or what went wrong with
    /// the last. Which maker's it is does not matter.
    pub(super) fn new(width: u32, height: u32, video: Video) -> Result<Self, String> {
        let com = Com::start();
        let platform = platform().ok_or("Windows has no Media Foundation")?;
        let size = (width, height);
        let mut why = "Windows lists no H.264 encoder".to_owned();
        for activate in listed(platform)? {
            let name = name_of(&activate);
            let made = Self::started(platform, &activate, size, video)
                .and_then(|mut trial| prove(&mut trial, size, video))
                .and_then(|()| {
                    // What was tried goes, and a fresh one records.
                    // SAFETY: a plain call on the activation object listed.
                    let _ = unsafe { activate.ShutdownObject() };
                    Self::started(platform, &activate, size, video)
                });
            match made {
                Ok(mut encoder) => {
                    tracing::info!("capture: the video encoder is {name}");
                    encoder.com = Some(com);
                    return Ok(encoder);
                }
                Err(error) => {
                    tracing::info!("capture: the video encoder {name} does not work: {error}");
                    why = error;
                }
            }
        }
        Err(why)
    }

    /// The encoder `activate` stands for, set up and started.
    fn started(
        platform: &'static Platform,
        activate: &IMFActivate,
        size: (u32, u32),
        video: Video,
    ) -> Result<Self, String> {
        let text = |error: windows::core::Error| error.message();
        // SAFETY: a plain call on the activation object listed.
        let transform: IMFTransform = unsafe { activate.ActivateObject() }.map_err(text)?;
        configure(&transform, video).map_err(text)?;
        set_types(platform, &transform, size, video).map_err(text)?;
        // SAFETY: a plain call on the encoder made above.
        let header = unsafe { transform.GetOutputCurrentType(0) }
            .ok()
            .and_then(|current| blob(&current, &MF_MT_MPEG_SEQUENCE_HEADER));
        Ok(Self {
            stage: Stage::started(platform, transform)?,
            header,
            frame_units: (MF_UNITS_A_SECOND / u64::from(video.fps.max(1))) as i64,
            com: None,
        })
    }
}

/// What the encoder gave, as access units with the ticks they are shown at.
fn samples(made: Vec<Made>) -> Vec<Sample> {
    made.into_iter()
        .map(|(stream, time)| Sample {
            stream,
            at: ticks_of(time),
        })
        .collect()
}

impl VideoEncoder for Encoder {
    fn codec(&self) -> Codec {
        Codec::H264
    }

    fn range(&self) -> Range {
        Range::Video
    }

    fn header(&self) -> Option<Vec<u8>> {
        self.header.clone()
    }

    fn frame(&mut self, nv12: &[u8], at: u64) -> Result<Vec<Sample>, String> {
        let made = self.stage.give(nv12, units_of(at), self.frame_units)?;
        Ok(samples(made))
    }

    fn end(&mut self) -> Vec<Sample> {
        samples(self.stage.end())
    }
}

/// Whether `encoder` gives a key frame a recording can begin with for [`TRIAL_PICTURES`] grey
/// pictures: starting is not enough, an encoder may start and then give nothing.
fn prove(encoder: &mut Encoder, (width, height): (u32, u32), video: Video) -> Result<(), String> {
    let (Ok(wide), Ok(high)) = (u16::try_from(width), u16::try_from(height)) else {
        return Err("the picture is too large".to_owned());
    };
    let mut writer = Writer::h264(wide, high);
    if let Some(header) = encoder.header() {
        writer.learn(&header);
    }
    let picture = vec![GREY; width as usize * height as usize * 3 / 2];
    let mut samples = Vec::new();
    for number in 0..TRIAL_PICTURES {
        let at = u64::from(number) * u64::from(video.ticks_per_frame());
        samples.extend(encoder.frame(&picture, at)?);
    }
    samples.extend(encoder.end());
    for sample in samples {
        writer
            .push(sample)
            .map_err(|_| "a frame was larger than a part".to_owned())?;
    }
    if writer.finish(video.ticks_per_frame()).is_empty() {
        return Err("it gave no picture".to_owned());
    }
    Ok(())
}

/// The name Windows lists `activate` under, for the log.
fn name_of(activate: &IMFActivate) -> String {
    let key = &MFT_FRIENDLY_NAME_Attribute;
    // SAFETY: the name's length, then the name into a buffer with room for its ending zero.
    unsafe {
        let length = activate.GetStringLength(key).unwrap_or(0) as usize;
        let mut name = vec![0u16; length + 1];
        match activate.GetString(key, &mut name, None) {
            Ok(()) => String::from_utf16_lossy(&name[..length]),
            Err(_) => "without a name".to_owned(),
        }
    }
}

/// The H.264 encoders Windows lists, the one it prefers first.
fn listed(platform: &Platform) -> Result<Vec<IMFActivate>, String> {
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
        return Ok(Vec::new());
    }
    // SAFETY: `count` activation objects Windows allocated; each is taken (and released) once,
    // then the list is freed as `MFTEnumEx` says.
    let activates: Vec<Option<IMFActivate>> = unsafe {
        let activates = (0..count as usize).map(|at| list.add(at).read()).collect();
        CoTaskMemFree(Some(list.cast()));
        activates
    };
    Ok(activates.into_iter().flatten().collect())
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
pub(in crate::capture::screen) fn blob(media_type: &IMFMediaType, key: &GUID) -> Option<Vec<u8>> {
    // SAFETY: the blob read into a buffer of the size the media type says.
    unsafe {
        let size = media_type.GetBlobSize(key).ok()?;
        let mut bytes = vec![0u8; size as usize];
        media_type.GetBlob(key, &mut bytes, None).ok()?;
        Some(bytes)
    }
}

/// Ticks of `TIMESCALE` as Media Foundation's units, and back.
fn units_of(ticks: u64) -> i64 {
    i64::try_from(u128::from(ticks) * u128::from(MF_UNITS_A_SECOND) / u128::from(TIMESCALE))
        .unwrap_or(i64::MAX)
}
fn ticks_of(units: i64) -> u64 {
    let units = u128::from(u64::try_from(units).unwrap_or(0));
    u64::try_from(units * u128::from(TIMESCALE) / u128::from(MF_UNITS_A_SECOND)).unwrap_or(u64::MAX)
}
