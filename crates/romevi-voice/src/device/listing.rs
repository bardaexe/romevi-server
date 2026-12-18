// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which wave device is the one the player chose in the launcher. The launcher lists Windows'
//! audio endpoints by their id and full name; a wave device knows its endpoint's id, and a
//! name cut to [`MAX_WAVE_NAME`] characters. The id decides; the name is the fallback for a
//! driver that does not say its endpoint.

#![cfg_attr(not(windows), allow(dead_code))]

use crate::state::Choice;

/// The most characters of a wave device's name.
pub(super) const MAX_WAVE_NAME: usize = 31;

/// One wave device: its endpoint's id (empty when the driver does not say) and its name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) id: String,
    pub(super) name: String,
}

/// The number of the wave device in `found` that is `choice`: the one with its id, else the
/// only one whose name is the chosen name (or, cut short, its start). None: no such device, or
/// two that cannot be told apart, and Windows' default is used.
pub(super) fn pick(found: &[Found], choice: &Choice) -> Option<usize> {
    if !choice.id.is_empty()
        && let Some(index) = found.iter().position(|device| device.id == choice.id)
    {
        return Some(index);
    }
    let named = |device: &Found| {
        !device.name.is_empty()
            && (device.name == choice.name
                || (device.name.chars().count() == MAX_WAVE_NAME
                    && choice.name.starts_with(&device.name)))
    };
    let mut matches = found.iter().enumerate().filter(|(_, device)| named(device));
    match (matches.next(), matches.next()) {
        (Some((index, _)), None) => Some(index),
        _ => None,
    }
}

/// The wave devices one direction has, through its own calls: the count, a device's name, and
/// a message to it by number.
#[cfg(windows)]
pub(super) mod windows_list {
    use super::{Found, MAX_WAVE_NAME};
    use windows::Win32::Media::{
        Audio::{
            HWAVEIN, HWAVEOUT, WAVEINCAPSW, WAVEOUTCAPSW, waveInGetDevCapsW, waveInGetNumDevs,
            waveInMessage, waveOutGetDevCapsW, waveOutGetNumDevs, waveOutMessage,
        },
        MMSYSERR_NOERROR,
        Multimedia::{DRV_QUERYFUNCTIONINSTANCEID, DRV_QUERYFUNCTIONINSTANCEIDSIZE},
    };

    /// The longest endpoint id taken, in bytes, terminator included.
    const MAX_ID_BYTES: u32 = 1024;
    /// The bytes of one character of a wide string.
    const WIDE_BYTES: u32 = 2;

    /// Text up to its terminator.
    fn text(wide: &[u16]) -> String {
        let end = wide.iter().position(|c| *c == 0).unwrap_or(wide.len());
        String::from_utf16_lossy(&wide[..end])
    }

    /// The endpoint id a device's driver answers through `message`; empty when it does not.
    fn endpoint(message: impl Fn(u32, usize, usize) -> u32) -> String {
        let mut size: u32 = 0;
        let asked = message(
            DRV_QUERYFUNCTIONINSTANCEIDSIZE,
            std::ptr::addr_of_mut!(size) as usize,
            0,
        );
        if asked != MMSYSERR_NOERROR || !(WIDE_BYTES..=MAX_ID_BYTES).contains(&size) {
            return String::new();
        }
        let mut wide = vec![0u16; (size / WIDE_BYTES) as usize];
        let answered = message(
            DRV_QUERYFUNCTIONINSTANCEID,
            wide.as_mut_ptr() as usize,
            size as usize,
        );
        if answered == MMSYSERR_NOERROR {
            text(&wide)
        } else {
            String::new()
        }
    }

    /// Every microphone, by its wave number.
    pub(in crate::device) fn inputs() -> Vec<Found> {
        // SAFETY: no arguments.
        let count = unsafe { waveInGetNumDevs() };
        (0..count as usize)
            .map(|number| {
                let mut caps = WAVEINCAPSW::default();
                // SAFETY: `caps` is a live structure of the size given.
                let read = unsafe {
                    waveInGetDevCapsW(number, &mut caps, size_of::<WAVEINCAPSW>() as u32)
                };
                let name = if read == MMSYSERR_NOERROR {
                    // The structure is packed: its name is copied out before it is read.
                    let name = caps.szPname;
                    text(&name[..=MAX_WAVE_NAME])
                } else {
                    String::new()
                };
                // A device's number stands in for its handle in a message to the device.
                let device = HWAVEIN(number as *mut core::ffi::c_void);
                let id = endpoint(|message, first, second| {
                    // SAFETY: the buffers `endpoint` passes are live and of the sizes it says.
                    unsafe { waveInMessage(Some(device), message, Some(first), Some(second)) }
                });
                Found { id, name }
            })
            .collect()
    }

    /// Every set of speakers, by its wave number.
    pub(in crate::device) fn outputs() -> Vec<Found> {
        // SAFETY: no arguments.
        let count = unsafe { waveOutGetNumDevs() };
        (0..count as usize)
            .map(|number| {
                let mut caps = WAVEOUTCAPSW::default();
                // SAFETY: `caps` is a live structure of the size given.
                let read = unsafe {
                    waveOutGetDevCapsW(number, &mut caps, size_of::<WAVEOUTCAPSW>() as u32)
                };
                let name = if read == MMSYSERR_NOERROR {
                    // The structure is packed: its name is copied out before it is read.
                    let name = caps.szPname;
                    text(&name[..=MAX_WAVE_NAME])
                } else {
                    String::new()
                };
                let device = HWAVEOUT(number as *mut core::ffi::c_void);
                let id = endpoint(|message, first, second| {
                    // SAFETY: as for the microphones.
                    unsafe { waveOutMessage(Some(device), message, first, second) }
                });
                Found { id, name }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(id: &str, name: &str) -> Found {
        Found {
            id: id.to_owned(),
            name: name.to_owned(),
        }
    }

    fn choice(id: &str, name: &str) -> Choice {
        Choice {
            id: id.to_owned(),
            name: name.to_owned(),
        }
    }

    #[test]
    fn the_id_decides_and_the_name_falls_back() {
        let long = "Headset Microphone (USB Audio Device)";
        let cut: String = long.chars().take(MAX_WAVE_NAME).collect();
        let devices = [
            found("{a}", "Microphone (Realtek)"),
            found("", &cut),
            found("{c}", "Line In"),
        ];
        assert_eq!(pick(&devices, &choice("{c}", "Whatever")), Some(2));
        // No id from the driver: the cut name is the start of the chosen one.
        assert_eq!(pick(&devices, &choice("{b}", long)), Some(1));
        assert_eq!(pick(&devices, &choice("", "Line In")), Some(2));
        // A short name must match whole: "Line" is not "Line In".
        assert_eq!(pick(&devices, &choice("{x}", "Line")), None);
        assert_eq!(pick(&devices, &choice("{x}", "Gone")), None);
        assert_eq!(pick(&[], &choice("{a}", "Microphone (Realtek)")), None);
        // Two devices with the same cut name cannot be told apart.
        let twins = [found("", &cut), found("", &cut)];
        assert_eq!(pick(&twins, &choice("{b}", long)), None);
    }
}
