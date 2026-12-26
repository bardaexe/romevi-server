// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The microphone and speakers the player chose (or Windows' default), a frame at a time.
//!
//! On Windows these are WinMM wave devices that signal an event when a buffer is done. A few
//! buffers stay queued with the device so audio flows between calls. The device writes into
//! (or reads from) those buffers on its own, so they are freed only once the device has given
//! every one of them back; if it cannot, they are left allocated for good.

#[cfg(windows)]
pub(crate) use wave::{Speakers, WindowsMicrophones};

mod listing;

/// How long a call waits for the device.
#[cfg_attr(not(windows), allow(dead_code))]
const DEVICE_WAIT_MS: u32 = 500;
/// Bytes of one microphone frame: one channel of 16-bit samples.
#[cfg_attr(not(windows), allow(dead_code))]
const MICROPHONE_FRAME_BYTES: u16 = 2;
/// Bits of one microphone sample.
#[cfg_attr(not(windows), allow(dead_code))]
const MICROPHONE_SAMPLE_BITS: u16 = 16;
/// Bytes of one speaker frame: two channels of 32-bit float samples.
#[cfg_attr(not(windows), allow(dead_code))]
const SPEAKER_FRAME_BYTES: u16 = 8;
/// Bits of one speaker sample.
#[cfg_attr(not(windows), allow(dead_code))]
const SPEAKER_SAMPLE_BITS: u16 = 32;

#[cfg(windows)]
mod wave {
    use std::{
        ptr,
        time::{Duration, Instant},
    };

    use windows::{
        Win32::{
            Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT},
            Media::{
                Audio::{
                    CALLBACK_EVENT, HWAVEIN, HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX,
                    WAVEHDR, WHDR_DONE, waveInAddBuffer, waveInClose, waveInOpen,
                    waveInPrepareHeader, waveInReset, waveInStart, waveInUnprepareHeader,
                    waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset,
                    waveOutUnprepareHeader, waveOutWrite,
                },
                MMSYSERR_BADDEVICEID, MMSYSERR_NOERROR,
            },
            System::Threading::{CreateEventW, WaitForSingleObject},
        },
        core::PCWSTR,
    };

    use super::{
        DEVICE_WAIT_MS, MICROPHONE_FRAME_BYTES, MICROPHONE_SAMPLE_BITS, SPEAKER_FRAME_BYTES,
        SPEAKER_SAMPLE_BITS,
        listing::{Found, pick, windows_list},
    };
    use crate::{
        FRAME_SAMPLES, SAMPLE_RATE, VoiceError,
        microphone::{Microphones, OpenMicrophone, Opened},
        state::Choice,
    };

    /// IEEE float samples (`mmreg.h`); not among the features this crate turns on.
    const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
    /// Buffers queued with the microphone: 160 ms of slack before frames are lost.
    const CAPTURE_BUFFERS: usize = 4;
    /// Buffers queued with the speakers: at most 120 ms ahead of the mix.
    const PLAYBACK_BUFFERS: usize = 3;

    /// The wave number of the device `choice` names among `found`, and that device.
    fn chosen(mut found: Vec<Found>, choice: &Choice) -> Option<(u32, Found)> {
        let index = pick(&found, choice)?;
        Some((u32::try_from(index).ok()?, found.swap_remove(index)))
    }

    /// The wave number of the speakers `choice` names; Windows' default when there is no choice
    /// or they are gone.
    fn speakers(choice: Option<&Choice>) -> u32 {
        let Some(choice) = choice else {
            return WAVE_MAPPER;
        };
        match chosen(windows_list::outputs(), choice) {
            Some((number, _)) => number,
            None => {
                tracing::info!(
                    "voice: the chosen speakers were not found; Windows' default is used"
                );
                WAVE_MAPPER
            }
        }
    }

    /// The microphones of this PC.
    pub(crate) struct WindowsMicrophones;

    impl Microphones for WindowsMicrophones {
        fn named(&mut self, choice: Option<&Choice>) -> Option<String> {
            let found = match choice {
                Some(choice) => chosen(windows_list::inputs(), choice).map(|(_, found)| found),
                None => windows_list::default_input(),
            };
            found.and_then(Found::known_by)
        }

        fn open(
            &mut self,
            choice: Option<&Choice>,
            stand_in: bool,
        ) -> Result<Box<dyn OpenMicrophone>, VoiceError> {
            let found = choice.map(|choice| chosen(windows_list::inputs(), choice));
            let (number, opened) = match found {
                None => (WAVE_MAPPER, Opened::Default),
                Some(Some((number, found))) => match found.known_by() {
                    Some(name) => (number, Opened::Chosen(name)),
                    None => return Err(VoiceError::Device(MMSYSERR_BADDEVICEID)),
                },
                Some(None) if stand_in => {
                    tracing::info!(
                        "voice: the chosen microphone was not found; Windows' default is used"
                    );
                    (WAVE_MAPPER, Opened::StandIn)
                }
                Some(None) => return Err(VoiceError::Device(MMSYSERR_BADDEVICEID)),
            };
            Microphone::open(number, opened).map(|device| Box::new(device) as _)
        }
    }

    /// A header aligned as the system's own, so its flags can be read in place.
    #[repr(C, align(8))]
    struct Header(WAVEHDR);

    fn check(code: u32) -> Result<(), VoiceError> {
        if code == MMSYSERR_NOERROR {
            Ok(())
        } else {
            Err(VoiceError::Device(code))
        }
    }

    /// An auto-reset event the device sets each time it is done with a buffer.
    struct Event(HANDLE);

    impl Event {
        fn new() -> Result<Self, VoiceError> {
            // SAFETY: an unnamed event with default security; the handle is closed on drop.
            unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
                .map(Self)
                .map_err(|e| VoiceError::Device(e.code().0 as u32))
        }

        fn as_callback(&self) -> usize {
            self.0.0 as usize
        }

        /// Waits until `header` is done, at most until `deadline`.
        fn wait_done(&self, header: *const Header, deadline: Instant) -> Result<(), VoiceError> {
            loop {
                if is_done(header) {
                    return Ok(());
                }
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(VoiceError::Device(WAIT_TIMEOUT.0));
                }
                let millis = u32::try_from(left.as_millis()).unwrap_or(u32::MAX).max(1);
                // SAFETY: the handle is a live event owned by `self`.
                unsafe { WaitForSingleObject(self.0, millis) };
            }
        }
    }

    impl Drop for Event {
        fn drop(&mut self) {
            // SAFETY: the handle is ours and closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// Whether the device is done with `header`. The device sets the flag on its own thread,
    /// so it is read from memory each time.
    fn is_done(header: *const Header) -> bool {
        // SAFETY: `header` points into a live, 8-aligned header array; the flag sits at an
        // aligned offset within it.
        let flags = unsafe { ptr::read_volatile(ptr::addr_of!((*header).0.dwFlags)) };
        flags & WHDR_DONE != 0
    }

    fn clear_done(header: *mut Header) {
        // SAFETY: as in `is_done`; called only while the device does not hold the header.
        unsafe {
            let flags = ptr::addr_of_mut!((*header).0.dwFlags);
            ptr::write_volatile(flags, ptr::read_volatile(flags) & !WHDR_DONE);
        }
    }

    fn deadline() -> Instant {
        Instant::now() + Duration::from_millis(u64::from(DEVICE_WAIT_MS))
    }

    /// Headers and the sample memory they point into, handed to the device as raw pointers so
    /// that nothing in Rust holds a reference while the device writes.
    struct Buffers<T> {
        headers: *mut [Header],
        samples: *mut [T],
    }

    impl<T: Copy + Default> Buffers<T> {
        fn new(count: usize, per_buffer: usize) -> Self {
            let samples = Box::into_raw(vec![T::default(); count * per_buffer].into_boxed_slice());
            let headers: Box<[Header]> = (0..count)
                .map(|i| {
                    // SAFETY: within the allocation just made.
                    let data = unsafe { samples.cast::<T>().add(i * per_buffer) };
                    Header(WAVEHDR {
                        lpData: windows::core::PSTR(data.cast()),
                        dwBufferLength: (per_buffer * size_of::<T>()) as u32,
                        ..WAVEHDR::default()
                    })
                })
                .collect();
            Self {
                headers: Box::into_raw(headers),
                samples,
            }
        }

        fn header(&self, index: usize) -> *mut Header {
            // SAFETY: callers pass an index below the count given to `new`.
            unsafe { self.headers.cast::<Header>().add(index) }
        }

        fn slot(&self, index: usize, per_buffer: usize) -> *mut T {
            // SAFETY: as in `header`.
            unsafe { self.samples.cast::<T>().add(index * per_buffer) }
        }

        /// Frees the memory: only once the device gave every buffer back.
        fn free(self) {
            // SAFETY: both came from `Box::into_raw` in `new` and are freed once.
            unsafe {
                drop(Box::from_raw(self.headers));
                drop(Box::from_raw(self.samples));
            }
        }
    }

    /// A microphone: 48 kHz, mono, 16-bit.
    struct Microphone {
        opened: Opened,
        device: HWAVEIN,
        event: Event,
        buffers: Option<Buffers<i16>>,
        prepared: usize,
        next: usize,
    }

    impl Microphone {
        /// Wave device `number`, which is `opened`.
        fn open(number: u32, opened: Opened) -> Result<Self, VoiceError> {
            let event = Event::new()?;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: SAMPLE_RATE,
                nAvgBytesPerSec: SAMPLE_RATE * u32::from(MICROPHONE_FRAME_BYTES),
                nBlockAlign: MICROPHONE_FRAME_BYTES,
                wBitsPerSample: MICROPHONE_SAMPLE_BITS,
                cbSize: 0,
            };
            let mut device = HWAVEIN::default();
            // SAFETY: `device` and `format` outlive the call; the event outlives the device.
            check(unsafe {
                waveInOpen(
                    Some(&mut device),
                    number,
                    &format,
                    Some(event.as_callback()),
                    None,
                    CALLBACK_EVENT,
                )
            })?;
            let mut microphone = Self {
                opened,
                device,
                event,
                buffers: Some(Buffers::new(CAPTURE_BUFFERS, FRAME_SAMPLES)),
                prepared: 0,
                next: 0,
            };
            microphone.queue_all()?;
            Ok(microphone)
        }

        fn queue_all(&mut self) -> Result<(), VoiceError> {
            let Some(buffers) = &self.buffers else {
                return Err(VoiceError::Frame);
            };
            for index in 0..CAPTURE_BUFFERS {
                let header = buffers.header(index);
                // SAFETY: the header and its memory stay put until the device returns them.
                unsafe {
                    check(waveInPrepareHeader(
                        self.device,
                        header.cast(),
                        size_of::<WAVEHDR>() as u32,
                    ))?;
                    self.prepared += 1;
                    check(waveInAddBuffer(
                        self.device,
                        header.cast(),
                        size_of::<WAVEHDR>() as u32,
                    ))?;
                }
            }
            // SAFETY: an open device.
            check(unsafe { waveInStart(self.device) })
        }
    }

    impl OpenMicrophone for Microphone {
        fn opened(&self) -> &Opened {
            &self.opened
        }

        /// The next 40 ms frame. Waits at most 500 ms for it.
        fn read(&mut self) -> Result<Vec<i16>, VoiceError> {
            let Some(buffers) = &self.buffers else {
                return Err(VoiceError::Frame);
            };
            let header = buffers.header(self.next);
            self.event.wait_done(header, deadline())?;
            // SAFETY: the device is done with this header until it is queued again.
            let recorded =
                unsafe { ptr::read_volatile(ptr::addr_of!((*header).0.dwBytesRecorded)) };
            if (recorded as usize) < FRAME_SAMPLES * 2 {
                return Err(VoiceError::Frame);
            }
            let slot = buffers.slot(self.next, FRAME_SAMPLES);
            // SAFETY: the slot holds FRAME_SAMPLES samples the device finished writing.
            let frame = unsafe { std::slice::from_raw_parts(slot, FRAME_SAMPLES) }.to_vec();
            clear_done(header);
            // SAFETY: a prepared header the device gave back.
            check(unsafe {
                waveInAddBuffer(self.device, header.cast(), size_of::<WAVEHDR>() as u32)
            })?;
            self.next = (self.next + 1) % CAPTURE_BUFFERS;
            Ok(frame)
        }
    }

    impl Drop for Microphone {
        fn drop(&mut self) {
            // SAFETY: the device is open; reset hands every queued buffer back.
            unsafe { waveInReset(self.device) };
            let mut returned = true;
            if let Some(buffers) = &self.buffers {
                for index in 0..self.prepared {
                    // SAFETY: a header prepared on this device.
                    let code = unsafe {
                        waveInUnprepareHeader(
                            self.device,
                            buffers.header(index).cast(),
                            size_of::<WAVEHDR>() as u32,
                        )
                    };
                    returned &= code == MMSYSERR_NOERROR;
                }
            }
            // SAFETY: closed once.
            returned &= unsafe { waveInClose(self.device) } == MMSYSERR_NOERROR;
            if let Some(buffers) = self.buffers.take() {
                if returned {
                    buffers.free();
                } else {
                    tracing::warn!("the microphone kept its buffers; leaving them allocated");
                }
            }
        }
    }

    /// Speakers: 48 kHz, stereo, 32-bit float.
    pub(crate) struct Speakers {
        device: HWAVEOUT,
        event: Event,
        buffers: Option<Buffers<f32>>,
        prepared: usize,
        /// Which buffers went to the device and may not be done yet.
        written: [bool; PLAYBACK_BUFFERS],
        next: usize,
    }

    impl Speakers {
        /// The speakers the player chose, or Windows' default.
        pub(crate) fn open(choice: Option<&Choice>) -> Result<Self, VoiceError> {
            let number = speakers(choice);
            let event = Event::new()?;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
                nChannels: 2,
                nSamplesPerSec: SAMPLE_RATE,
                nAvgBytesPerSec: SAMPLE_RATE * u32::from(SPEAKER_FRAME_BYTES),
                nBlockAlign: SPEAKER_FRAME_BYTES,
                wBitsPerSample: SPEAKER_SAMPLE_BITS,
                cbSize: 0,
            };
            let mut device = HWAVEOUT::default();
            // SAFETY: as for the microphone.
            check(unsafe {
                waveOutOpen(
                    Some(&mut device),
                    number,
                    &format,
                    Some(event.as_callback()),
                    None,
                    CALLBACK_EVENT,
                )
            })?;
            let mut speakers = Self {
                device,
                event,
                buffers: Some(Buffers::new(PLAYBACK_BUFFERS, FRAME_SAMPLES * 2)),
                prepared: 0,
                written: [false; PLAYBACK_BUFFERS],
                next: 0,
            };
            if let Some(buffers) = &speakers.buffers {
                for index in 0..PLAYBACK_BUFFERS {
                    // SAFETY: the header and its memory stay put until unprepared.
                    check(unsafe {
                        waveOutPrepareHeader(
                            speakers.device,
                            buffers.header(index).cast(),
                            size_of::<WAVEHDR>() as u32,
                        )
                    })?;
                    speakers.prepared += 1;
                }
            }
            Ok(speakers)
        }

        /// Plays one 40 ms stereo frame (left and right interleaved). Waits at most 500 ms for
        /// room with the device.
        pub(crate) fn play(&mut self, frame: &[f32]) -> Result<(), VoiceError> {
            if frame.len() != FRAME_SAMPLES * 2 {
                return Err(VoiceError::Frame);
            }
            let Some(buffers) = &self.buffers else {
                return Err(VoiceError::Frame);
            };
            let header = buffers.header(self.next);
            if self.written[self.next] {
                self.event.wait_done(header, deadline())?;
            }
            let slot = buffers.slot(self.next, FRAME_SAMPLES * 2);
            // SAFETY: the device does not hold this buffer now; it has room for a frame.
            unsafe { ptr::copy_nonoverlapping(frame.as_ptr(), slot, frame.len()) };
            clear_done(header);
            // SAFETY: a prepared header the device does not hold.
            check(unsafe {
                waveOutWrite(self.device, header.cast(), size_of::<WAVEHDR>() as u32)
            })?;
            self.written[self.next] = true;
            self.next = (self.next + 1) % PLAYBACK_BUFFERS;
            Ok(())
        }
    }

    impl Drop for Speakers {
        fn drop(&mut self) {
            // SAFETY: the device is open; reset hands every queued buffer back.
            unsafe { waveOutReset(self.device) };
            let mut returned = true;
            if let Some(buffers) = &self.buffers {
                for index in 0..self.prepared {
                    // SAFETY: a header prepared on this device.
                    let code = unsafe {
                        waveOutUnprepareHeader(
                            self.device,
                            buffers.header(index).cast(),
                            size_of::<WAVEHDR>() as u32,
                        )
                    };
                    returned &= code == MMSYSERR_NOERROR;
                }
            }
            // SAFETY: closed once.
            returned &= unsafe { waveOutClose(self.device) } == MMSYSERR_NOERROR;
            if let Some(buffers) = self.buffers.take() {
                if returned {
                    buffers.free();
                } else {
                    tracing::warn!("the speakers kept their buffers; leaving them allocated");
                }
            }
        }
    }
}

/// Elsewhere there is no device yet: voice refuses to start before it gets here.
#[cfg(not(windows))]
mod none {
    use crate::{
        VoiceError,
        microphone::{Microphones, OpenMicrophone},
        state::Choice,
    };

    pub(crate) struct WindowsMicrophones;
    pub(crate) struct Speakers;

    impl Microphones for WindowsMicrophones {
        fn named(&mut self, _choice: Option<&Choice>) -> Option<String> {
            None
        }
        fn open(
            &mut self,
            _choice: Option<&Choice>,
            _stand_in: bool,
        ) -> Result<Box<dyn OpenMicrophone>, VoiceError> {
            Err(VoiceError::Start("voice needs Windows audio".into()))
        }
    }

    impl Speakers {
        pub(crate) fn open(_choice: Option<&Choice>) -> Result<Self, VoiceError> {
            Err(VoiceError::Start("voice needs Windows audio".into()))
        }
        pub(crate) fn play(&mut self, _frame: &[f32]) -> Result<(), VoiceError> {
            Err(VoiceError::Frame)
        }
    }
}

#[cfg(not(windows))]
pub(crate) use none::{Speakers, WindowsMicrophones};
