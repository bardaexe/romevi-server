// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which pad the player used last, for the automatic look: Xbox-type pads through XInput (the
//! system's `xinput1_4.dll`, loaded by its full path), any other game pad as raw HID reports on
//! a message-only window of the framework's own. Sony's pads show the PlayStation symbols. The
//! keyboard and mouse are seen in the framework's input poll (`super::keys_used`).
//!
//! Raw input is asked for game pads and joysticks only, and only when nothing else in the game
//! has asked for them already (one window a process gets them): the mouse and keyboard stay
//! with the runtime.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use romevi_prompts::device::{Device, SONY, sony_in_use, xinput_in_use};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, GetRegisteredRawInputDevices,
    HRAWINPUT, RAWINPUTDEVICE, RAWINPUTDEVICELIST, RAWINPUTHEADER, RID_DEVICE_INFO, RID_INPUT,
    RIDEV_INPUTSINK, RIDI_DEVICEINFO, RIM_TYPEHID, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_INPUT,
};
use windows::core::{PCWSTR, s, w};

/// Microsoft's vendor id: its pads are read through XInput, with its deadzones.
const MICROSOFT: u32 = 0x045E;
/// The generic desktop usage page, and its joystick and game pad usages.
const DESKTOP: u16 = 0x01;
const JOYSTICK: u16 = 0x04;
const GAME_PAD: u16 = 0x05;
/// How often XInput is asked.
const XINPUT_EVERY: Duration = Duration::from_millis(50);
/// A Sony pad used this recently wins over XInput (a tool may show it as an Xbox pad too).
const SONY_WINS_FOR: Duration = Duration::from_secs(2);

/// When a Sony pad was last in use, in milliseconds since [`START`]; 0 for never.
static SONY_AT: AtomicU64 = AtomicU64::new(0);
static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn now_ms() -> u64 {
    let start = *START.get_or_init(Instant::now);
    u64::try_from(start.elapsed().as_millis())
        .unwrap_or(u64::MAX)
        .max(1)
}

fn sony_recently() -> bool {
    let at = SONY_AT.load(Ordering::Relaxed);
    at != 0 && now_ms().saturating_sub(at) < SONY_WINS_FOR.as_millis() as u64
}

/// The pad connected at the start, if any: a Sony pad first, then an XInput pad.
pub(super) fn connected() -> Option<Device> {
    if hid_devices()
        .iter()
        .any(|&(_, vendor, _)| vendor == u32::from(SONY))
    {
        return Some(Device::PlayStation);
    }
    let get_state = xinput()?;
    (0..4)
        .any(|pad| {
            let mut state = XInputState::default();
            // SAFETY: the system's XInputGetState, with a state of its layout.
            unsafe { get_state(pad, &raw mut state) == 0 }
        })
        .then_some(Device::Xbox)
}

/// Starts both readers; each reports a pad in use through `used`.
pub(super) fn start(used: fn(Device)) {
    let _ = START.get_or_init(Instant::now);
    if let Some(get_state) = xinput() {
        let spawned = std::thread::Builder::new()
            .name("romevi-prompts-xinput".into())
            .spawn(move || poll_xinput(get_state, used));
        if let Err(error) = spawned {
            tracing::warn!("prompts: XInput not read: {error}");
        }
    } else {
        tracing::info!("prompts: no XInput; Xbox pads are seen as raw game pads only");
    }
    let spawned = std::thread::Builder::new()
        .name("romevi-prompts-hid".into())
        .spawn(move || read_hid(used));
    if let Err(error) = spawned {
        tracing::warn!("prompts: game pads not read: {error}");
    }
}

/// `XINPUT_STATE`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct XInputState {
    packet: u32,
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    sticks: [i16; 4],
}

const _: () = assert!(std::mem::size_of::<XInputState>() == 16);

type GetState = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

/// `XInputGetState` of the system's `xinput1_4.dll`, by its full path: never a copy beside the
/// game.
fn xinput() -> Option<GetState> {
    let mut folder = [0u16; 260];
    // SAFETY: the buffer is ours, its length given with it.
    let len = unsafe { GetSystemDirectoryW(Some(&mut folder)) } as usize;
    if len == 0 || len >= folder.len() {
        return None;
    }
    let path: Vec<u16> = folder[..len]
        .iter()
        .copied()
        .chain("\\xinput1_4.dll".encode_utf16())
        .chain([0])
        .collect();
    // SAFETY: a NUL-terminated path; the library stays loaded for the process.
    let library = unsafe { LoadLibraryW(PCWSTR(path.as_ptr())) }.ok()?;
    // SAFETY: as above; the name is NUL-terminated.
    let found = unsafe { GetProcAddress(library, s!("XInputGetState")) }?;
    // SAFETY: XInputGetState's documented signature.
    Some(unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, GetState>(found) })
}

fn poll_xinput(get_state: GetState, used: fn(Device)) {
    let mut packets = [None::<u32>; 4];
    loop {
        for (pad, last) in (0u32..).zip(packets.iter_mut()) {
            let mut state = XInputState::default();
            // SAFETY: the system's XInputGetState, with a state of its layout.
            if unsafe { get_state(pad, &raw mut state) } != 0 {
                *last = None;
                continue;
            }
            let changed = last.is_some_and(|packet| packet != state.packet);
            *last = Some(state.packet);
            if changed
                && xinput_in_use(
                    state.buttons,
                    [state.left_trigger, state.right_trigger],
                    state.sticks,
                )
                && !sony_recently()
            {
                used(Device::Xbox);
            }
        }
        std::thread::sleep(XINPUT_EVERY);
    }
}

/// The HID devices attached now: handle, vendor, product.
fn hid_devices() -> Vec<(isize, u32, u32)> {
    let size = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut count = 0u32;
    // SAFETY: with no list the call only counts.
    if unsafe { GetRawInputDeviceList(None, &raw mut count, size) } == u32::MAX || count == 0 {
        return Vec::new();
    }
    let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
    // SAFETY: the list has room for `count` entries.
    let got = unsafe { GetRawInputDeviceList(Some(list.as_mut_ptr()), &raw mut count, size) };
    if got == u32::MAX {
        return Vec::new();
    }
    list.truncate(got as usize);
    list.iter()
        .filter(|entry| entry.dwType == RIM_TYPEHID)
        .filter_map(|entry| {
            let (vendor, product) = device_ids(entry.hDevice)?;
            Some((entry.hDevice.0 as isize, vendor, product))
        })
        .collect()
}

/// A HID device's vendor and product.
fn device_ids(device: HANDLE) -> Option<(u32, u32)> {
    let mut info = RID_DEVICE_INFO {
        cbSize: std::mem::size_of::<RID_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    let mut size = info.cbSize;
    // SAFETY: the info is ours, of the size given.
    let got = unsafe {
        GetRawInputDeviceInfoW(
            Some(device),
            RIDI_DEVICEINFO,
            Some((&raw mut info).cast()),
            &raw mut size,
        )
    };
    if got == u32::MAX || got == 0 || info.dwType != RIM_TYPEHID {
        return None;
    }
    // SAFETY: a HID device's info, as its type says.
    let hid = unsafe { info.Anonymous.hid };
    Some((hid.dwVendorId, hid.dwProductId))
}

/// Whether anything of this process already gets raw input of `usage`.
fn taken(usage: u16) -> bool {
    let size = std::mem::size_of::<RAWINPUTDEVICE>() as u32;
    let mut count = 0u32;
    // SAFETY: with no list the call only counts.
    unsafe { GetRegisteredRawInputDevices(None, &raw mut count, size) };
    if count == 0 {
        return false;
    }
    let mut list = vec![RAWINPUTDEVICE::default(); count as usize];
    // SAFETY: the list has room for `count` entries.
    let got =
        unsafe { GetRegisteredRawInputDevices(Some(list.as_mut_ptr()), &raw mut count, size) };
    if got == u32::MAX {
        // Unknown: leave it to whoever has it.
        return true;
    }
    list.iter().take(got as usize).any(|device| {
        device.usUsagePage == DESKTOP && (device.usUsage == usage || device.usUsage == 0)
    })
}

/// One HID device as read so far.
struct Seen {
    vendor: u32,
    product: u32,
    last: Vec<u8>,
}

fn read_hid(used: fn(Device)) {
    // SAFETY: a message-only window of the system's static class, ours for the thread's life.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("romevi-prompts"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    };
    let Ok(window) = window else {
        tracing::warn!("prompts: no window for game pads; they are not told apart");
        return;
    };
    let wanted: Vec<RAWINPUTDEVICE> = [JOYSTICK, GAME_PAD]
        .into_iter()
        .filter(|&usage| !taken(usage))
        .map(|usage| RAWINPUTDEVICE {
            usUsagePage: DESKTOP,
            usUsage: usage,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: window,
        })
        .collect();
    if wanted.is_empty() {
        tracing::info!("prompts: game pads are read by the game already; XInput only");
        return;
    }
    // SAFETY: entries of the documented layout, with our window.
    if let Err(error) =
        unsafe { RegisterRawInputDevices(&wanted, std::mem::size_of::<RAWINPUTDEVICE>() as u32) }
    {
        tracing::warn!("prompts: game pads not read: {error}");
        return;
    }
    let mut devices: HashMap<isize, Seen> = HashMap::new();
    let mut buffer: Vec<u64> = Vec::new();
    let mut message = MSG::default();
    // SAFETY: this thread's own queue, the message ours.
    while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.as_bool() {
        if message.message == WM_INPUT {
            let input = HRAWINPUT(message.lParam.0 as _);
            if let Some(device) = report(input, &mut buffer, &mut devices) {
                used(device);
            }
        }
        // SAFETY: as above; the default handling frees what `WM_INPUT` holds.
        unsafe { DispatchMessageW(&raw const message) };
    }
}

/// The device a raw report shows in use, if it shows one.
fn report(
    input: HRAWINPUT,
    buffer: &mut Vec<u64>,
    devices: &mut HashMap<isize, Seen>,
) -> Option<Device> {
    let header = std::mem::size_of::<RAWINPUTHEADER>() as u32;
    let mut size = 0u32;
    // SAFETY: with no buffer the call gives the size.
    unsafe { GetRawInputData(input, RID_INPUT, None, &raw mut size, header) };
    if size < header + 8 || size > 1 << 16 {
        return None;
    }
    buffer.clear();
    buffer.resize((size as usize).div_ceil(8), 0);
    // SAFETY: the buffer has room for `size` bytes, 8-aligned.
    let got = unsafe {
        GetRawInputData(
            input,
            RID_INPUT,
            Some(buffer.as_mut_ptr().cast()),
            &raw mut size,
            header,
        )
    };
    if got == u32::MAX || got < header + 8 {
        return None;
    }
    // SAFETY: the system has written `got` bytes into the buffer.
    let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), got as usize) };
    // SAFETY: the buffer starts with the header, aligned.
    let head = unsafe { &*buffer.as_ptr().cast::<RAWINPUTHEADER>() };
    if head.dwType != RIM_TYPEHID.0 {
        return None;
    }
    let key = head.hDevice.0 as isize;
    let seen = match devices.entry(key) {
        std::collections::hash_map::Entry::Occupied(seen) => seen.into_mut(),
        std::collections::hash_map::Entry::Vacant(new) => {
            let (vendor, product) = device_ids(head.hDevice)?;
            new.insert(Seen {
                vendor,
                product,
                last: Vec::new(),
            })
        }
    };
    let at = header as usize;
    let each = u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
    let count = u32::from_le_bytes(bytes.get(at + 4..at + 8)?.try_into().ok()?) as usize;
    let reports = bytes.get(at + 8..at + 8 + each.checked_mul(count)?)?;
    let mut in_use = false;
    for one in reports.chunks(each.max(1)) {
        in_use |= if seen.vendor == u32::from(SONY) {
            sony_in_use(seen.product as u16, one).unwrap_or(false)
        } else {
            let changed = !seen.last.is_empty() && seen.last != one;
            seen.last.clear();
            seen.last.extend_from_slice(one);
            changed
        };
    }
    if !in_use {
        return None;
    }
    if seen.vendor == u32::from(SONY) {
        SONY_AT.store(now_ms(), Ordering::Relaxed);
        return Some(Device::PlayStation);
    }
    // Microsoft's pads are XInput's, with its deadzones.
    (seen.vendor != MICROSOFT && !sony_recently()).then_some(Device::Xbox)
}
