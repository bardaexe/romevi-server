// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pixels of the portraits the game makes (`_STREAMING_PRESET_RENDER_CHARACTER`).
//!
//! The game draws a portrait into one of eight pictures of its own and leaves it there for as long as
//! the portrait is kept. Once all eight are taken it makes no more, and there is no native that gives one
//! back. It has a second way, though, for a portrait that has a folder: its picture is read back from the
//! graphics card and free again at once, and a job of the game's writes it to a file. So an order of ours
//! ([`ours`]) is given a folder's name ([`added`]), and where the job would write the file it hands us the
//! pixels ([`saved`]). Nothing is written to the disk. The caller makes a picture of its own of them.
//!
//! Every other portrait goes the game's way in both functions. Read from the game's code on 2026-12-29.

use std::ffi::{c_char, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use super::code::{self, Code};
use crate::callhook;
use crate::image::{Image, LOWEST_ADDRESS};

/// A portrait taken into the game's table: `(order: {u32 name, char* folder}*, what fills it*)`.
const ADDED: Code = Code {
    name: "a portrait taken into the table",
    rva: 0x30_8240,
    bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC B8 01 00 00",
};
const ADDED_MOVED: usize = 8;
/// The job that writes a portrait's file: `u8 (job*)`, the writer at +0x20 of the job.
const SAVED: Code = Code {
    name: "the job that saves a portrait",
    rva: 0x261_9E30,
    bytes: "41 57 41 56 41 54 56 57 55 53 48 81 EC 30 01 00 00 4C 8B 71 20 4D 85 F6",
};
const SAVED_MOVED: usize = 6;

const ORDER_FOLDER: usize = 0x8;
const JOB_WRITER: usize = 0x20;
/// The writer: how far it is, what it does, for which portrait, and the picture it read back.
const WRITER_STATE: usize = 0x80;
const WRITER_DOES: usize = 0x88;
const WRITER_NAME: usize = 0x8C;
const WRITER_PICTURE: usize = 0x98;
const STATE_TO_SAVE: u32 = 3;
const STATE_SAVED: u32 = 6;
const DOES_SAVE: u32 = 2;
/// The picture: its sides (u16), its format, its pixels, their bytes, and what says where one lies.
const PICTURE_WIDTH: usize = 0x8;
const PICTURE_HEIGHT: usize = 0xA;
const PICTURE_FORMAT: usize = 0xF;
const PICTURE_PIXELS: usize = 0x18;
const PICTURE_BYTES: usize = 0x24;
const PICTURE_PLACES: usize = 0x38;
/// The method of that last one: `u32 (this, x, y, z, layer)`, the pixel's offset.
const PLACE_OF: usize = 0x10;
/// The formats (as `DXGI_FORMAT`) that are read.
const RGBA16: u8 = 0x0B;
const RGBA8: u8 = 0x1C;
const RGBA8_SRGB: u8 = 0x1D;

/// The names of our orders.
pub const FIRST_NAME: u32 = 0x524F_4D00;
const LAST_NAME: u32 = 0x524F_FFFF;
/// The folder's name an order of ours carries; no such folder is made.
const FOLDER: &std::ffi::CStr = c"romevi";
/// A portrait's longer side once it is ours: a tile shows it at 172 pixels on the largest usual screen.
const SIDE: usize = 256;
const RGBA: usize = 4;
/// A portrait covers 35 to 50 % of its picture. One of a person whose parts are not all there shows a
/// few specks, only the hair or nothing: below this many percent it is no portrait.
const LEAST_COVERED: usize = 25;
/// The alpha from which a pixel counts as covered.
const SOLID: u8 = 128;

static ADDED_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static SAVED_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(true);
/// What came of our orders, by their names.
static READY: Mutex<Vec<(u32, Result<Portrait, String>)>> = Mutex::new(Vec::new());

/// A portrait's pixels, four bytes each: red, green, blue, alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Portrait {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// How much of it is not seen through, in percent.
    pub covered: usize,
}

fn ready() -> std::sync::MutexGuard<'static, Vec<(u32, Result<Portrait, String>)>> {
    READY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether a portrait's name is one of our orders'.
fn ours(name: u32) -> bool {
    (FIRST_NAME..=LAST_NAME).contains(&name)
}

/// Puts both hooks in, or none. Only while the runtime attaches the framework, before any game thread
/// runs.
pub fn install(image: &Image) {
    if !code::all_hold(image, &[&ADDED, &SAVED]) {
        tracing::warn!("portraits: the game's functions are not as expected, so few are made");
        return;
    }
    let hooks = [
        (
            &SAVED,
            SAVED_MOVED,
            saved as *const () as usize,
            &SAVED_ORIGINAL,
        ),
        (
            &ADDED,
            ADDED_MOVED,
            added as *const () as usize,
            &ADDED_ORIGINAL,
        ),
    ];
    for (code, moved, replacement, original) in hooks {
        let title = code::runs(code.bytes).swap_remove(0).1;
        let entry = image.at(code.rva) as usize;
        // SAFETY: at attach, before any game thread runs; each replacement has its function's ABI, and the
        // moved bytes are whole pushes.
        let hooked =
            unsafe { callhook::chain_detour(entry, &title[..moved], replacement, original) };
        if let Err(error) = hooked {
            tracing::warn!("portraits: {}: {error}", code.name);
            return;
        }
    }
    INSTALLED.store(true, Ordering::Release);
}

/// Whether an order's pixels come to [`take`]. If not, its picture stays the game's and one of eight.
pub fn copied() -> bool {
    INSTALLED.load(Ordering::Acquire) && WANTED.load(Ordering::Acquire)
}

/// The pixels did not come: later orders go the game's own way.
pub fn give_up_copies() {
    WANTED.store(false, Ordering::Release);
}

/// The pixels of the portrait ordered as `name`, once they are there, or why they are of no use.
pub fn take(name: u32) -> Option<Result<Portrait, String>> {
    let mut ready = ready();
    let place = ready.iter().position(|(own, _)| *own == name)?;
    let (_, found) = ready.swap_remove(place);
    // Those of orders nobody waits for any more.
    ready.clear();
    Some(found)
}

extern "system" fn added(order: *mut c_void, fills: *const c_void) {
    if copied() && !order.is_null() {
        // SAFETY: the game's order, on its caller's stack: a name and a pointer it reads after this.
        unsafe {
            let folder = order.byte_add(ORDER_FOLDER).cast::<*const c_char>();
            if ours(order.cast::<u32>().read()) && folder.read().is_null() {
                folder.write(FOLDER.as_ptr());
            }
        }
    }
    // SAFETY: the trampoline runs the game's function.
    let original: extern "system" fn(*mut c_void, *const c_void) =
        unsafe { std::mem::transmute(ADDED_ORIGINAL.load(Ordering::Acquire)) };
    original(order, fills);
}

extern "system" fn saved(job: *mut c_void) -> u8 {
    // SAFETY: the game's job, and the writer it names.
    if let Some(writer) = unsafe { writer_of_ours(job) } {
        // SAFETY: the writer's picture was read back, and nothing else uses it until the state says so.
        let came = unsafe {
            (
                writer.byte_add(WRITER_NAME).cast::<u32>().read(),
                read(writer),
            )
        };
        ready().push(came);
        // SAFETY: the writer's own state, which the game's function sets the same way at its end.
        unsafe { AtomicU32::from_ptr(writer.byte_add(WRITER_STATE).cast()) }
            .store(STATE_SAVED, Ordering::Release);
        return 1;
    }
    // SAFETY: the trampoline runs the game's function.
    let original: extern "system" fn(*mut c_void) -> u8 =
        unsafe { std::mem::transmute(SAVED_ORIGINAL.load(Ordering::Acquire)) };
    original(job)
}

/// The job's writer, if it is about to save a portrait of ours.
///
/// # Safety
/// `job` is the game's.
unsafe fn writer_of_ours(job: *mut c_void) -> Option<*mut c_void> {
    if job.is_null() {
        return None;
    }
    // SAFETY: the caller's; the writer lives as long as the game.
    unsafe {
        let writer = job.byte_add(JOB_WRITER).cast::<*mut c_void>().read();
        let field = |at: usize| writer.byte_add(at).cast::<u32>().read();
        (!writer.is_null()
            && field(WRITER_STATE) == STATE_TO_SAVE
            && field(WRITER_DOES) == DOES_SAVE
            && ours(field(WRITER_NAME)))
        .then_some(writer)
    }
}

/// The picture the writer read back.
///
/// # Safety
/// `writer` is the game's, with a finished picture or none.
unsafe fn read(writer: *const c_void) -> Result<Portrait, String> {
    // SAFETY: the caller's; the fields are the ones the game's own function reads.
    let picture = unsafe {
        writer
            .byte_add(WRITER_PICTURE)
            .cast::<*const c_void>()
            .read()
    };
    if (picture as u64) < LOWEST_ADDRESS {
        return Err("a portrait came without its picture".into());
    }
    // SAFETY: as above.
    let (width, height, format, pixels, bytes, places) = unsafe {
        (
            picture.byte_add(PICTURE_WIDTH).cast::<u16>().read(),
            picture.byte_add(PICTURE_HEIGHT).cast::<u16>().read(),
            picture.byte_add(PICTURE_FORMAT).cast::<u8>().read(),
            picture.byte_add(PICTURE_PIXELS).cast::<*const u8>().read(),
            picture.byte_add(PICTURE_BYTES).cast::<u32>().read(),
            picture
                .byte_add(PICTURE_PLACES)
                .cast::<*const c_void>()
                .read(),
        )
    };
    if (pixels as u64) < LOWEST_ADDRESS || (places as u64) < LOWEST_ADDRESS {
        return Err("a portrait's picture is empty".into());
    }
    // SAFETY: the pixels the picture owns, as many as it says.
    let data = unsafe { std::slice::from_raw_parts(pixels, bytes as usize) };
    type PlaceOf = extern "system" fn(*const c_void, u32, u32, u32, u32) -> u32;
    // SAFETY: the object's method, as the game's function calls it for each pixel.
    let place_of: PlaceOf = unsafe {
        let methods = places.cast::<*const c_void>().read();
        std::mem::transmute(methods.byte_add(PLACE_OF).cast::<usize>().read())
    };
    let (width, height) = (usize::from(width), usize::from(height));
    let at = |x: usize, y: usize| place_of(places, x as u32, y as u32, 0, 0) as usize;
    let (width, height, pixels) = smaller(width, height, format, data, at)?;
    let covered = covered(&pixels);
    if covered < LEAST_COVERED {
        return Err(format!("a portrait shows nobody ({covered} % covered)"));
    }
    tracing::debug!("portraits: one covers {covered} % ({width}x{height}, format {format:#x})");
    Ok(Portrait {
        width: width as u32,
        height: height as u32,
        pixels,
        covered,
    })
}

/// How much of a picture is not seen through, in percent.
fn covered(pixels: &[u8]) -> usize {
    let (pixels, _) = pixels.as_chunks::<RGBA>();
    let solid = pixels.iter().filter(|pixel| pixel[3] >= SOLID).count();
    solid * 100 / pixels.len().max(1)
}

/// `data` as RGBA, at most [`SIDE`] pixels a side: each pixel is the middle of those it stands for.
/// `at` says where a pixel lies.
fn smaller(
    width: usize,
    height: usize,
    format: u8,
    data: &[u8],
    at: impl Fn(usize, usize) -> usize,
) -> Result<(usize, usize, Vec<u8>), String> {
    // A pixel's bytes, and the ones among them that are the higher byte of a colour.
    let (size, high) = match format {
        RGBA8 | RGBA8_SRGB => (RGBA, [0, 1, 2, 3]),
        RGBA16 => (2 * RGBA, [1, 3, 5, 7]),
        other => return Err(format!("a portrait of the unknown format {other:#x}")),
    };
    if width == 0 || height == 0 {
        return Err("a portrait without a size".into());
    }
    let step = width.max(height).div_ceil(SIDE);
    let (wide, tall) = ((width / step).max(1), (height / step).max(1));
    let mut out = Vec::with_capacity(wide * tall * RGBA);
    for (y, x) in (0..tall).flat_map(|y| (0..wide).map(move |x| (y, x))) {
        let mut sums = [0usize; RGBA];
        let mut count = 0;
        for down in y * step..((y + 1) * step).min(height) {
            for right in x * step..((x + 1) * step).min(width) {
                let start = at(right, down);
                let pixel = data
                    .get(start..start + size)
                    .ok_or("a portrait's pixels end early")?;
                for (sum, place) in sums.iter_mut().zip(high) {
                    *sum += usize::from(pixel[place]);
                }
                count += 1;
            }
        }
        out.extend(sums.map(|sum| (sum / count) as u8));
    }
    Ok((wide, tall, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_portrait_is_made_smaller_and_a_small_one_stays() {
        // Rows with room behind them, as the graphics card's are.
        let (width, height, row) = (512, 512, 512 * RGBA + 64);
        let mut data = vec![0u8; row * height];
        for y in 0..height {
            for x in 0..width {
                let bright = if x % 2 == 0 { 100 } else { 200 };
                data[y * row + x * RGBA..][..RGBA].copy_from_slice(&[bright, 0, 7, 255]);
            }
        }
        let at = |x: usize, y: usize| y * row + x * RGBA;
        let (wide, tall, pixels) = smaller(width, height, RGBA8, &data, at).unwrap();
        assert_eq!((wide, tall, pixels.len()), (SIDE, SIDE, SIDE * SIDE * RGBA));
        assert!(pixels.chunks(RGBA).all(|pixel| pixel == [150, 0, 7, 255]));
        let small = smaller(2, 1, RGBA8, &data, at).unwrap();
        assert_eq!(small, (2, 1, vec![100, 0, 7, 255, 200, 0, 7, 255]));
    }

    #[test]
    fn a_wider_format_gives_its_higher_bytes_and_a_broken_picture_an_error() {
        let data = [9, 10, 9, 20, 9, 30, 9, 40];
        let one = smaller(1, 1, RGBA16, &data, |_, _| 0).unwrap();
        assert_eq!(one, (1, 1, vec![10, 20, 30, 40]));
        assert!(smaller(2, 1, RGBA16, &data, |x, _| x * 8).is_err());
        assert!(smaller(1, 1, 0x62, &data, |_, _| 0).is_err());
        assert!(smaller(0, 1, RGBA8, &data, |_, _| 0).is_err());
    }

    #[test]
    fn a_few_specks_are_no_portrait() {
        let mut pixels = [0u8; 100 * RGBA];
        assert_eq!(covered(&pixels), 0);
        for pixel in pixels.as_chunks_mut::<RGBA>().0.iter_mut().take(9) {
            pixel[3] = 255;
        }
        assert!(covered(&pixels) < LEAST_COVERED);
        assert!(covered(&[255; 8 * RGBA]) >= LEAST_COVERED);
        assert_eq!(covered(&[]), 0);
    }

    #[test]
    fn a_portrait_is_taken_once_and_only_ours_are_touched() {
        let portrait = Portrait {
            width: 1,
            height: 1,
            pixels: vec![1; RGBA],
            covered: 0,
        };
        ready().push((FIRST_NAME + 3, Ok(portrait.clone())));
        assert_eq!(take(FIRST_NAME + 4), None);
        assert_eq!(take(FIRST_NAME + 3), Some(Ok(portrait)));
        assert_eq!(take(FIRST_NAME + 3), None);
        assert!(ours(FIRST_NAME) && !ours(FIRST_NAME - 1) && !ours(0));
    }
}
