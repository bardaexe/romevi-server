// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pictures and sound through Windows' encoders ([`Stage`]), by Media Foundation's basic processing
//! model: a sample in (`ProcessInput`), then every sample it has ready out (`ProcessOutput`) until
//! it needs more input.

use std::mem::ManuallyDrop;

use windows::Win32::Media::MediaFoundation::{
    IMFSample, IMFTransform, MF_E_NOTACCEPTING, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_E_TRANSFORM_STREAM_CHANGE, MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_END_STREAMING,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
};

use super::platform::Platform;

/// The most samples taken out after one in: more means the encoder is not doing what it says.
const MOST_OUT: usize = 64;

/// What a transform gave: the bytes, and their time in Media Foundation's units.
pub(in crate::capture::screen) type Made = (Vec<u8>, i64);

/// A started transform with one stream in and one out.
pub(in crate::capture::screen) struct Stage {
    platform: &'static Platform,
    transform: IMFTransform,
    /// Bytes an output sample needs, when the transform does not give its own.
    output_bytes: Option<u32>,
}

fn text(error: windows::core::Error) -> String {
    error.message()
}

/// `bytes` as a sample at `time` for `duration` (Media Foundation's units).
fn input(
    platform: &Platform,
    bytes: &[u8],
    time: i64,
    duration: i64,
) -> windows::core::Result<IMFSample> {
    let length = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    let buffer = platform.buffer(length)?;
    let sample = platform.sample()?;
    // SAFETY: the buffer was made `length` bytes long; it is locked for the copy and unlocked.
    unsafe {
        let mut data = std::ptr::null_mut();
        buffer.Lock(&mut data, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(length)?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
    }
    Ok(sample)
}

/// The bytes in `sample`, and its time.
fn read(sample: &IMFSample) -> windows::core::Result<Made> {
    // SAFETY: the sample's bytes, locked for the copy and unlocked.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let mut data = std::ptr::null_mut();
        let mut length = 0u32;
        buffer.Lock(&mut data, None, Some(&mut length))?;
        let bytes = std::slice::from_raw_parts(data, length as usize).to_vec();
        buffer.Unlock()?;
        Ok((bytes, sample.GetSampleTime().unwrap_or(0)))
    }
}

impl Stage {
    /// `transform`, its types set, started.
    pub(in crate::capture::screen) fn started(
        platform: &'static Platform,
        transform: IMFTransform,
    ) -> Result<Self, String> {
        // SAFETY: plain calls on a transform whose types are set.
        let info = unsafe {
            let info = transform.GetOutputStreamInfo(0).map_err(text)?;
            for message in [
                MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
                MFT_MESSAGE_NOTIFY_START_OF_STREAM,
            ] {
                transform.ProcessMessage(message, 0).map_err(text)?;
            }
            info
        };
        let provides =
            MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0;
        Ok(Self {
            platform,
            transform,
            output_bytes: (info.dwFlags & provides as u32 == 0).then_some(info.cbSize.max(1)),
        })
    }

    /// `bytes` at `time` for `duration` in, and everything that is ready out.
    pub(in crate::capture::screen) fn give(
        &mut self,
        bytes: &[u8],
        time: i64,
        duration: i64,
    ) -> Result<Vec<Made>, String> {
        let sample = input(self.platform, bytes, time, duration).map_err(text)?;
        let mut out = Vec::new();
        // SAFETY: a sample of the input type the transform was given.
        let given = unsafe { self.transform.ProcessInput(0, &sample, 0) };
        match given {
            Ok(()) => {}
            Err(error) if error.code() == MF_E_NOTACCEPTING => {
                out = self.pull()?;
                // SAFETY: as above, once the transform gave what it held.
                unsafe { self.transform.ProcessInput(0, &sample, 0) }.map_err(text)?;
            }
            Err(error) => return Err(error.message()),
        }
        out.extend(self.pull()?);
        Ok(out)
    }

    /// No more goes in: what it still held.
    pub(in crate::capture::screen) fn end(&mut self) -> Vec<Made> {
        // SAFETY: the documented messages that end a stream, then its last output.
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
        }
        let last = self.pull().unwrap_or_default();
        // SAFETY: as above.
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        }
        last
    }

    /// An empty sample for the transform to write into, when it does not give its own.
    fn output(&self) -> Result<Option<IMFSample>, String> {
        let Some(bytes) = self.output_bytes else {
            return Ok(None);
        };
        let sample = self.platform.sample().map_err(text)?;
        let buffer = self.platform.buffer(bytes).map_err(text)?;
        // SAFETY: a buffer of ours added to a sample of ours.
        unsafe { sample.AddBuffer(&buffer) }.map_err(text)?;
        Ok(Some(sample))
    }

    /// Everything the transform has ready.
    fn pull(&mut self) -> Result<Vec<Made>, String> {
        let mut out = Vec::new();
        while out.len() < MOST_OUT {
            let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(self.output()?),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0;
            // SAFETY: one output buffer for the transform's one stream; what it holds after the call
            // (a sample, events) is taken back and released below, each once.
            let (result, sample) = unsafe {
                let result = self.transform.ProcessOutput(0, &mut buffers, &mut status);
                let sample = ManuallyDrop::take(&mut buffers[0].pSample);
                drop(ManuallyDrop::take(&mut buffers[0].pEvents));
                (result, sample)
            };
            match result {
                Ok(()) => {
                    if let Some(sample) = sample {
                        out.push(read(&sample).map_err(text)?);
                    }
                }
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.restate()?,
                Err(error) => return Err(error.message()),
            }
        }
        Ok(out)
    }

    /// The transform changed its output: its first offered type is taken, and its sample size.
    fn restate(&mut self) -> Result<(), String> {
        // SAFETY: plain calls on the transform.
        unsafe {
            let offered = self.transform.GetOutputAvailableType(0, 0).map_err(text)?;
            self.transform.SetOutputType(0, &offered, 0).map_err(text)?;
            let info = self.transform.GetOutputStreamInfo(0).map_err(text)?;
            if self.output_bytes.is_some() {
                self.output_bytes = Some(info.cbSize.max(1));
            }
        }
        Ok(())
    }
}
