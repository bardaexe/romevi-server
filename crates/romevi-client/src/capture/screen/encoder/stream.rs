// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pictures through Windows' H.264 encoder ([`super::media_foundation::Encoder`]), by Media Foundation's basic
//! processing model: a sample in (`ProcessInput`), then every sample it has ready out
//! (`ProcessOutput`) until it needs more input.

use std::mem::ManuallyDrop;

use windows::Win32::Media::MediaFoundation::{
    IMFSample, MF_E_NOTACCEPTING, MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE,
    MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_END_STREAMING,
    MFT_OUTPUT_DATA_BUFFER,
};

use super::super::convert::Range;
use super::VideoEncoder;
use super::media_foundation::{Encoder, ticks_of, units_of};
use super::platform::Platform;
use romevi_session::mp4::{Codec, Sample};

/// The most samples taken out after one in: more means the encoder is not doing what it says.
const MOST_OUT: usize = 64;

/// `nv12` as a sample shown at `time` for `duration` (Media Foundation's units).
fn input(
    platform: &Platform,
    nv12: &[u8],
    time: i64,
    duration: i64,
) -> windows::core::Result<IMFSample> {
    let length = u32::try_from(nv12.len()).unwrap_or(u32::MAX);
    let buffer = platform.buffer(length)?;
    let sample = platform.sample()?;
    // SAFETY: the buffer was made `length` bytes long; it is locked for the copy and unlocked.
    unsafe {
        let mut data = std::ptr::null_mut();
        buffer.Lock(&mut data, None, None)?;
        std::ptr::copy_nonoverlapping(nv12.as_ptr(), data, nv12.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(length)?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
    }
    Ok(sample)
}

/// An empty sample for the encoder to write into, when it does not give its own.
fn output(encoder: &Encoder) -> Result<Option<IMFSample>, String> {
    let Some(bytes) = encoder.output_bytes else {
        return Ok(None);
    };
    let text = |error: windows::core::Error| error.message();
    let sample = encoder.platform.sample().map_err(text)?;
    let buffer = encoder.platform.buffer(bytes).map_err(text)?;
    // SAFETY: a buffer of ours added to a sample of ours.
    unsafe { sample.AddBuffer(&buffer) }.map_err(text)?;
    Ok(Some(sample))
}

/// The access unit in `sample`, and when it is shown.
fn read(sample: &IMFSample) -> windows::core::Result<Sample> {
    // SAFETY: the sample's bytes, locked for the copy and unlocked.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let mut data = std::ptr::null_mut();
        let mut length = 0u32;
        buffer.Lock(&mut data, None, Some(&mut length))?;
        let stream = std::slice::from_raw_parts(data, length as usize).to_vec();
        buffer.Unlock()?;
        let at = ticks_of(sample.GetSampleTime().unwrap_or(0));
        Ok(Sample { stream, at })
    }
}

/// Every access unit the encoder has ready.
fn pull(encoder: &mut Encoder) -> Result<Vec<Sample>, String> {
    let mut out = Vec::new();
    while out.len() < MOST_OUT {
        let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: ManuallyDrop::new(output(encoder)?),
            dwStatus: 0,
            pEvents: ManuallyDrop::new(None),
        }];
        let mut status = 0;
        // SAFETY: one output buffer for the encoder's one stream; what it holds after the call
        // (a sample, events) is taken back and released below, each once.
        let (result, sample) = unsafe {
            let result = encoder
                .transform
                .ProcessOutput(0, &mut buffers, &mut status);
            let sample = ManuallyDrop::take(&mut buffers[0].pSample);
            drop(ManuallyDrop::take(&mut buffers[0].pEvents));
            (result, sample)
        };
        match result {
            Ok(()) => {
                if let Some(sample) = sample {
                    out.push(read(&sample).map_err(|error| error.message())?);
                }
            }
            Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
            Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => restate(encoder)?,
            Err(error) => return Err(error.message()),
        }
    }
    Ok(out)
}

/// The encoder changed its output: its first offered type is taken, and its sample size.
fn restate(encoder: &mut Encoder) -> Result<(), String> {
    let text = |error: windows::core::Error| error.message();
    // SAFETY: plain calls on the encoder.
    unsafe {
        let offered = encoder
            .transform
            .GetOutputAvailableType(0, 0)
            .map_err(text)?;
        encoder
            .transform
            .SetOutputType(0, &offered, 0)
            .map_err(text)?;
        let info = encoder.transform.GetOutputStreamInfo(0).map_err(text)?;
        if encoder.output_bytes.is_some() {
            encoder.output_bytes = Some(info.cbSize.max(1));
        }
    }
    Ok(())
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
        let sample = input(self.platform, nv12, units_of(at), self.frame_units)
            .map_err(|error| error.message())?;
        let mut out = Vec::new();
        // SAFETY: a sample of the input type the encoder was given.
        let given = unsafe { self.transform.ProcessInput(0, &sample, 0) };
        match given {
            Ok(()) => {}
            Err(error) if error.code() == MF_E_NOTACCEPTING => {
                out = pull(self)?;
                // SAFETY: as above, once the encoder gave what it held.
                unsafe { self.transform.ProcessInput(0, &sample, 0) }
                    .map_err(|error| error.message())?;
            }
            Err(error) => return Err(error.message()),
        }
        out.extend(pull(self)?);
        Ok(out)
    }

    fn end(&mut self) -> Vec<Sample> {
        // SAFETY: the documented messages that end a stream, then its last output.
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
        }
        let last = pull(self).unwrap_or_default();
        // SAFETY: as above.
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        }
        last
    }
}
