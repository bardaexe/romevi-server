// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! WinMM devices owned and driven on their audio thread. No callback enters Rust.
use crate::{FRAME_SAMPLES, VoiceError};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
        Media::Audio::*,
        System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject},
    },
    core::PSTR,
};

fn checked(code: u32) -> Result<(), VoiceError> {
    if code == 0 {
        Ok(())
    } else {
        Err(VoiceError::Device(code))
    }
}
fn header_size() -> u32 {
    u32::try_from(std::mem::size_of::<WAVEHDR>()).unwrap_or(0)
}
fn format(channels: u16, bits: u16, kind: u16) -> WAVEFORMATEX {
    let align = channels * (bits / 8);
    WAVEFORMATEX {
        wFormatTag: kind,
        nChannels: channels,
        nSamplesPerSec: 48000,
        nAvgBytesPerSec: 48000 * u32::from(align),
        nBlockAlign: align,
        wBitsPerSample: bits,
        cbSize: 0,
    }
}
struct Event(HANDLE);
impl Event {
    fn new() -> Result<Self, VoiceError> {
        // SAFETY: creates an unnamed auto-reset event, owned until Drop.
        unsafe { CreateEventW(None, false, false, None) }
            .map(Self)
            .map_err(|e| VoiceError::Speech(e.to_string()))
    }
    fn wait(&self) -> bool {
        // SAFETY: live event handle, bounded wait; WinMM signals buffer completion.
        (unsafe { WaitForSingleObject(self.0, 500) }) == WAIT_OBJECT_0
    }
    fn reset(&self) -> Result<(), VoiceError> {
        // SAFETY: this wrapper owns the live event and no buffer is queued yet.
        unsafe { ResetEvent(self.0) }.map_err(|e| VoiceError::Speech(e.to_string()))
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns the event and closes it after the wave device.
        if let Err(error) = unsafe { CloseHandle(self.0) } {
            tracing::warn!(%error,"voice event close failed");
        }
    }
}

pub(crate) struct Input {
    device: HWAVEIN,
    event: Event,
}
impl Input {
    pub fn open() -> Result<Self, VoiceError> {
        let event = Event::new()?;
        let mut device = HWAVEIN::default();
        // SAFETY: format/output are valid for open; CALLBACK_EVENT retains only the
        // event handle, owned alongside the device. No native callback crosses Rust.
        checked(unsafe {
            waveInOpen(
                Some(&mut device),
                WAVE_MAPPER,
                &format(1, 16, 1),
                Some(event.0.0.addr()),
                None,
                CALLBACK_EVENT,
            )
        })?;
        Ok(Self { device, event })
    }
    pub fn capture(&mut self) -> Result<Vec<i16>, VoiceError> {
        self.event.reset()?;
        let mut samples = vec![0i16; FRAME_SAMPLES];
        let mut header = Box::new(WAVEHDR {
            lpData: PSTR(samples.as_mut_ptr().cast()),
            dwBufferLength: u32::try_from(FRAME_SAMPLES * 2).map_err(|_| VoiceError::Frame)?,
            ..WAVEHDR::default()
        });
        // SAFETY: buffers/header remain stable, exclusive and live until reset and
        // unprepare have returned them; they are not read while owned by WinMM.
        unsafe {
            checked(waveInPrepareHeader(
                self.device,
                &mut *header,
                header_size(),
            ))?;
            let result = (|| {
                checked(waveInAddBuffer(self.device, &mut *header, header_size()))?;
                checked(waveInStart(self.device))?;
                if !self.event.wait() {
                    return Err(VoiceError::Device(33));
                }
                Ok(())
            })();
            let reset = waveInReset(self.device);
            if reset != 0 {
                // A failed reset leaves native ownership uncertain. Preserve the
                // allocations instead of freeing memory the device could still use.
                std::mem::forget(header);
                std::mem::forget(samples);
                return Err(VoiceError::Device(reset));
            }
            let unprepare = waveInUnprepareHeader(self.device, &mut *header, header_size());
            if unprepare != 0 {
                std::mem::forget(header);
                std::mem::forget(samples);
                return Err(VoiceError::Device(unprepare));
            }
            result?;
        }
        if usize::try_from(header.dwBytesRecorded).map_err(|_| VoiceError::Frame)?
            != FRAME_SAMPLES * 2
        {
            return Err(VoiceError::Frame);
        }
        Ok(samples)
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        // SAFETY: this thread exclusively owns the device; capture returned buffers.
        let result = unsafe { waveInClose(self.device) };
        if result != 0 {
            tracing::warn!(code = result, "voice input close failed");
        }
    }
}

pub(crate) struct Output {
    device: HWAVEOUT,
    event: Event,
}
impl Output {
    pub fn open() -> Result<Self, VoiceError> {
        let event = Event::new()?;
        let mut device = HWAVEOUT::default();
        // SAFETY: valid stereo float format and owned output/event storage.
        checked(unsafe {
            waveOutOpen(
                Some(&mut device),
                WAVE_MAPPER,
                &format(2, 32, 3),
                Some(event.0.0.addr()),
                None,
                CALLBACK_EVENT,
            )
        })?;
        Ok(Self { device, event })
    }
    pub fn play(&mut self, samples: &[f32]) -> Result<(), VoiceError> {
        self.event.reset()?;
        if samples.len() != FRAME_SAMPLES * 2 {
            return Err(VoiceError::Frame);
        }
        let mut samples = samples.to_vec();
        let mut header = Box::new(WAVEHDR {
            lpData: PSTR(samples.as_mut_ptr().cast()),
            dwBufferLength: u32::try_from(samples.len() * 4).map_err(|_| VoiceError::Frame)?,
            ..WAVEHDR::default()
        });
        // SAFETY: owned stable buffers live until completion/reset/unprepare. The
        // device only reads audio; no Rust access overlaps native ownership.
        unsafe {
            checked(waveOutPrepareHeader(
                self.device,
                &mut *header,
                header_size(),
            ))?;
            let result = (|| {
                checked(waveOutWrite(self.device, &mut *header, header_size()))?;
                if self.event.wait() {
                    Ok(())
                } else {
                    Err(VoiceError::Device(33))
                }
            })();
            let reset = waveOutReset(self.device);
            if reset != 0 {
                std::mem::forget(header);
                std::mem::forget(samples);
                return Err(VoiceError::Device(reset));
            }
            let unprepare = waveOutUnprepareHeader(self.device, &mut *header, header_size());
            if unprepare != 0 {
                std::mem::forget(header);
                std::mem::forget(samples);
                return Err(VoiceError::Device(unprepare));
            }
            result
        }
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: output's synchronous play has returned every buffer.
        let result = unsafe { waveOutClose(self.device) };
        if result != 0 {
            tracing::warn!(code = result, "voice output close failed");
        }
    }
}
