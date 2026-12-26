// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Windows' own AAC encoder, a Media Foundation transform, written from Microsoft's documentation
//! ("AAC Encoder"): 48 kHz stereo in 16 bits in, raw AAC units of [`SOUND_UNIT`] samples out. ROME VI
//! ships no audio codec.

use windows::Win32::Media::MediaFoundation::{
    AACMFTEncoder, IMFMediaType, IMFTransform, MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION,
    MF_MT_AAC_PAYLOAD_TYPE, MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
    MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_MT_USER_DATA, MFAudioFormat_AAC, MFAudioFormat_PCM,
    MFMediaType_Audio,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::GUID;

use romevi_session::mp4::AAC_LC_48000_STEREO;
use romevi_session::screen::{SOUND_BYTES_PER_SECOND, SOUND_CHANNELS, SOUND_RATE, SOUND_UNIT};

use super::SoundEncoder;
use crate::capture::screen::encoder::media_foundation::{MF_UNITS_A_SECOND, blob};
use crate::capture::screen::encoder::platform::{Platform, platform};
use crate::capture::screen::encoder::stream::{Made, Stage};

/// Bits and bytes of a sample, and bytes of a frame, before encoding.
const SAMPLE_BITS: u32 = 16;
const SAMPLE_BYTES: u32 = SAMPLE_BITS / 8;
const FRAME_BYTES: u32 = SAMPLE_BYTES * SOUND_CHANNELS as u32;
/// AAC without any wrapping (`MF_MT_AAC_PAYLOAD_TYPE`).
const RAW: u32 = 0;
/// AAC LC, level 2 (ISO/IEC 14496-3, 1.5.2.4).
const PROFILE_LEVEL: u32 = 0x29;
/// Where in `MF_MT_USER_DATA` the decoder's configuration is: after the rest of a `HEAACWAVEINFO`.
const CONFIG_AT: usize = 12;
/// The largest unit an AAC encoder makes of two channels (ISO/IEC 14496-3, 4.5.3.1: 6144 bits each).
const LARGEST_UNIT: usize = 6144 / 8 * SOUND_CHANNELS as usize;
/// The units the encoder is tried on before it records: about a second.
const TRIAL_UNITS: usize = 47;

/// The encoder, started.
pub(super) struct Encoder {
    stage: Stage,
    /// The units given to it.
    given: u64,
}

/// An encoder that proved itself. COM is started on this thread.
pub(super) fn windows() -> Result<Box<dyn SoundEncoder>, String> {
    let platform = platform().ok_or("Windows has no Media Foundation")?;
    let made = Encoder::started(platform)
        .and_then(prove)
        // What was tried goes, and a fresh one records.
        .and_then(|()| Encoder::started(platform));
    match made {
        Ok(encoder) => Ok(Box::new(encoder)),
        Err(why) => Err(format!("this PC has no sound encoder that works ({why})")),
    }
}

/// Whether `encoder` gives about as many units as it takes: a second of a quiet hum.
fn prove(mut encoder: Encoder) -> Result<(), String> {
    let hum: Vec<i16> = (0..SOUND_UNIT * u32::from(SOUND_CHANNELS))
        .map(|sample| (sample as i16 % 200) - 100)
        .collect();
    let mut units = 0;
    for _ in 0..TRIAL_UNITS {
        units += encoder.unit(&hum)?.len();
    }
    units += encoder.end().len();
    if units.abs_diff(TRIAL_UNITS) > 2 {
        return Err(format!("it made {units} units of {TRIAL_UNITS}"));
    }
    Ok(())
}

/// A sound type of `kind` at `bytes` a second.
fn sound(platform: &Platform, kind: &GUID, bytes: u32) -> windows::core::Result<IMFMediaType> {
    let made = platform.media_type()?;
    // SAFETY: plain attribute calls on a media type this owns.
    unsafe {
        made.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        made.SetGUID(&MF_MT_SUBTYPE, kind)?;
        for (key, value) in [
            (&MF_MT_AUDIO_BITS_PER_SAMPLE, SAMPLE_BITS),
            (&MF_MT_AUDIO_SAMPLES_PER_SECOND, SOUND_RATE),
            (&MF_MT_AUDIO_NUM_CHANNELS, u32::from(SOUND_CHANNELS)),
            (&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes),
        ] {
            made.SetUINT32(key, value)?;
        }
    }
    Ok(made)
}

impl Encoder {
    fn started(platform: &'static Platform) -> Result<Self, String> {
        let transform = Self::set_up(platform).map_err(|error| error.message())?;
        // SAFETY: a plain call on the encoder made above.
        let config = unsafe { transform.GetOutputCurrentType(0) }
            .ok()
            .and_then(|current| blob(&current, &MF_MT_USER_DATA))
            .and_then(|data| data.get(CONFIG_AT..).map(<[u8]>::to_vec));
        if config.as_deref() != Some(&AAC_LC_48000_STEREO) {
            return Err(format!("its sound is of another kind: {config:02x?}"));
        }
        Ok(Self {
            stage: Stage::started(platform, transform)?,
            given: 0,
        })
    }

    /// The encoder with its types, the input's first, as its documentation has it.
    fn set_up(platform: &Platform) -> windows::core::Result<IMFTransform> {
        let input = sound(platform, &MFAudioFormat_PCM, SOUND_RATE * FRAME_BYTES)?;
        let output = sound(platform, &MFAudioFormat_AAC, SOUND_BYTES_PER_SECOND)?;
        // SAFETY: a system COM class in this process, then plain calls on it and on types this owns.
        unsafe {
            let transform: IMFTransform =
                CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)?;
            input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, FRAME_BYTES)?;
            output.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, RAW)?;
            output.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, PROFILE_LEVEL)?;
            transform.SetInputType(0, &input, 0)?;
            transform.SetOutputType(0, &output, 0)?;
            Ok(transform)
        }
    }
}

/// The units in what the encoder gave.
fn units(made: Vec<Made>) -> Result<Vec<Vec<u8>>, String> {
    let units: Vec<Vec<u8>> = made.into_iter().map(|(unit, _)| unit).collect();
    let fits = |unit: &Vec<u8>| (1..=LARGEST_UNIT).contains(&unit.len());
    if units.iter().all(fits) {
        Ok(units)
    } else {
        Err("its encoder gave a unit of an impossible size".to_owned())
    }
}

impl SoundEncoder for Encoder {
    fn unit(&mut self, stereo: &[i16]) -> Result<Vec<Vec<u8>>, String> {
        let bytes: Vec<u8> = stereo
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect();
        // Counted, not added up: the units' times never drift.
        let time = |unit: u64| {
            (unit * u64::from(SOUND_UNIT) * MF_UNITS_A_SECOND / u64::from(SOUND_RATE)) as i64
        };
        let (from, to) = (time(self.given), time(self.given + 1));
        self.given += 1;
        units(self.stage.give(&bytes, from, to - from)?)
    }

    fn end(&mut self) -> Vec<Vec<u8>> {
        units(self.stage.end()).unwrap_or_default()
    }
}
