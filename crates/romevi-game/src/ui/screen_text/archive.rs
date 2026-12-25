// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/game_font.rs` (`install`, `made`, `Archive`, `opened`,
// `smallest_movie`, `build`, `atlas`, `possible`, `status`). Changed by the ROME VI contributors,
// 2026: the hook goes in with ROME VI's chained detour at attach; the game's memory is read with
// the runtime's guarded reads, and the archive's calls are called at the checked functions the
// checked vtable holds; the movie is read once, under a lock of its own; names written out.

//! The game's fonts read while it starts. The game keeps its menu fonts as one Scaleform movie in
//! `scaleform_fontlib.rpf` and opens that archive only for a moment, early. A hook on the
//! factory that makes the game's archive objects sees it open, and the smallest uncompressed
//! movie in it is read with the archive's own calls, by its place in the archive: never from
//! disk. A worker thread then draws the movie's fonts ([`super::atlas`]). Nothing of the game is
//! written anywhere or sent: the movie stays in memory until it is drawn, the drawing until the
//! game ends.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use super::atlas::{self, Atlas};
use super::code::{self, Slot};
use super::movie;
use crate::image::{Image, LOWEST_ADDRESS};

/// Where the factory's own first bytes go on: set by the hook's install.
static TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
/// Whether the hook is in.
static HOOKED: AtomicBool = AtomicBool::new(false);
/// Whether the movie was read: it is read once, under this lock.
static READ_ONCE: Mutex<bool> = Mutex::new(false);
/// Why the font archive opened but gave no movie, for [`status`].
static WHY: Mutex<String> = Mutex::new(String::new());
/// The drawn fonts, or why there are none.
static ATLAS: OnceLock<Result<Atlas, String>> = OnceLock::new();
/// The longest archive path read, in bytes.
const MOST_PATH: u64 = 512;
/// The bytes of a movie's signature, read first.
const SIGNATURE: usize = 3;

/// Check the archive's functions and put the hook in. Only while the runtime attaches the
/// framework, before any game thread runs; once.
pub fn install(image: &Image) -> Result<(), String> {
    if HOOKED.load(Ordering::Acquire) {
        return Ok(());
    }
    checked(image)?;
    let moved = crate::ui::code::runs(code::FACTORY.bytes)
        .first()
        .filter(|(offset, run)| *offset == 0 && run.len() >= code::FACTORY_MOVED)
        .map(|(_, run)| run[..code::FACTORY_MOVED].to_vec())
        .ok_or("the archive factory's first bytes cannot move")?;
    // SAFETY: at attach, before any game thread runs; the factory's bytes were checked, and
    // `made` has its ABI.
    unsafe {
        crate::callhook::chain_detour(
            image.at(code::FACTORY.rva) as usize,
            &moved,
            made as *const () as usize,
            &TRAMPOLINE,
        )
    }
    .map_err(|error| format!("{}: {error}", code::FACTORY.name))?;
    HOOKED.store(true, Ordering::Release);
    Ok(())
}

/// Whether every function used matches its bytes and every vtable slot holds its function.
fn checked(image: &Image) -> Result<(), String> {
    let codes = [&code::FACTORY, &code::OPEN_BY_INDEX];
    let functions = codes
        .into_iter()
        .chain(code::SLOTS.iter().map(|slot| &slot.code));
    // Each is checked (and logged), not only up to the first that fails.
    let held: Vec<bool> = functions
        .map(|function| crate::ui::code::holds(image, function))
        .collect();
    let slots = code::SLOTS.iter().all(|slot| {
        image.read_u64(image.at(code::ARCHIVE_VTABLE + slot.offset))
            == Some(image.at(slot.code.rva))
    });
    if held.into_iter().all(|held| held) && slots {
        Ok(())
    } else {
        Err("the archive calls are not as expected on this build".into())
    }
}

/// The factory, hooked: the title's own, then a look at the archive it made.
extern "system" fn made(
    source: usize,
    out: *mut usize,
    third: u64,
    fourth: usize,
    fifth: usize,
    sixth: u64,
    seventh: u64,
) -> *mut usize {
    type Make = extern "system" fn(usize, *mut usize, u64, usize, usize, u64, u64) -> *mut usize;
    let image = Image::get();
    let read_out = || image.and_then(|image| image.read_u64(out as u64));
    let before = read_out();
    // SAFETY: the trampoline runs the factory's own first bytes, then the rest of it.
    let make: Make = unsafe { std::mem::transmute(TRAMPOLINE.load(Ordering::Acquire)) };
    let result = make(source, out, third, fourth, fifth, sixth, seventh);
    if let Some(image) = image
        && !out.is_null()
        && ATLAS.get().is_none()
        && let Some(archive) = read_out().filter(|archive| Some(*archive) != before)
    {
        opened(image, archive as usize);
    }
    result
}

/// One of the game's archive objects, its vtable checked: its calls are the checked functions.
struct Archive<'a> {
    image: &'a Image,
    object: usize,
}

impl Archive<'_> {
    fn function(&self, slot: &Slot) -> usize {
        self.image.at(slot.code.rva) as usize
    }

    /// Its path, as far as it can be read.
    fn name(&self) -> String {
        // SAFETY: the checked name call (`code::NAME`), on a checked archive.
        let path = unsafe {
            let name: extern "system" fn(usize) -> u64 =
                std::mem::transmute(self.function(&code::NAME));
            name(self.object)
        };
        let mut bytes = Vec::new();
        if path < LOWEST_ADDRESS {
            return String::new();
        }
        for at in path..path + MOST_PATH {
            match self.image.read::<1>(at) {
                Some([0]) | None => break,
                Some([byte]) => bytes.push(byte),
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// How many files it holds: its file list keeps the count.
    fn files(&self) -> u32 {
        self.image
            .read_u64(self.object as u64 + code::FILE_LIST)
            .filter(|&list| list >= LOWEST_ADDRESS)
            .and_then(|list| self.image.read_u32(list + code::FILE_COUNT))
            .unwrap_or(0)
    }

    fn open(&self, index: u32) -> Option<i64> {
        // SAFETY: the checked open by index (`code::OPEN_BY_INDEX`), on a checked archive.
        let handle = unsafe {
            let open: extern "system" fn(usize, u32) -> usize =
                std::mem::transmute(self.image.at(code::OPEN_BY_INDEX.rva) as usize);
            open(self.object, index)
        };
        (handle != 0).then_some(handle as i64)
    }

    fn size(&self, handle: i64) -> i64 {
        // SAFETY: the checked size call (`code::SIZE`), with a handle the archive gave.
        unsafe {
            let size: extern "system" fn(usize, i64) -> i32 =
                std::mem::transmute(self.function(&code::SIZE));
            i64::from(size(self.object, handle))
        }
    }

    fn read(&self, handle: i64, into: &mut [u8]) -> i32 {
        let length = into.len().min(i32::MAX as usize) as i32;
        // SAFETY: the checked read call (`code::READ`), with a handle the archive gave and a
        // buffer of ours of `length` bytes.
        unsafe {
            let read: extern "system" fn(usize, i64, *mut u8, i32) -> i32 =
                std::mem::transmute(self.function(&code::READ));
            read(self.object, handle, into.as_mut_ptr(), length)
        }
    }

    fn close(&self, handle: i64) {
        // SAFETY: the checked close call (`code::CLOSE`), with a handle the archive gave.
        unsafe {
            let close: extern "system" fn(usize, i64) -> i32 =
                std::mem::transmute(self.function(&code::CLOSE));
            close(self.object, handle);
        }
    }
}

/// An archive was made: when it is the font archive, its movie is read and drawn.
fn opened(image: &Image, object: usize) {
    if object as u64 <= LOWEST_ADDRESS
        || image.read_u64(object as u64) != Some(image.at(code::ARCHIVE_VTABLE))
    {
        return;
    }
    let archive = Archive { image, object };
    if !archive
        .name()
        .to_ascii_lowercase()
        .ends_with(code::FONT_ARCHIVE)
    {
        return;
    }
    let mut read = READ_ONCE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if *read {
        return;
    }
    match smallest_movie(&archive) {
        Ok(movie) => {
            *read = true;
            drop(read);
            draw(movie);
        }
        Err(why) => note(format!("the font archive opened, but {why}")),
    }
}

fn note(why: String) {
    tracing::warn!("screen text: {why}");
    *WHY.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = why;
}

/// The smallest uncompressed Scaleform movie of the archive, read whole.
fn smallest_movie(archive: &Archive) -> Result<Vec<u8>, String> {
    let count = archive.files();
    if !(1..=code::MOST_FILES).contains(&count) {
        return Err(format!("its file list holds {count}"));
    }
    let mut best: Option<(u32, i64)> = None;
    for index in 0..count {
        let Some(handle) = archive.open(index) else {
            continue;
        };
        let size = archive.size(handle);
        let mut head = [0u8; SIGNATURE];
        let got = if size >= SIGNATURE as i64 {
            archive.read(handle, &mut head)
        } else {
            0
        };
        archive.close(handle);
        let movie = got >= SIGNATURE as i32 && movie::is_movie(&head);
        if movie
            && size <= code::MOST_MOVIE_BYTES
            && best.is_none_or(|(_, smallest)| size < smallest)
        {
            best = Some((index, size));
        }
    }
    let (index, size) = best.ok_or("there is no movie in it")?;
    let handle = archive
        .open(index)
        .ok_or("the movie could not be opened again")?;
    let mut bytes = vec![0u8; size as usize];
    let mut at = 0;
    while at < bytes.len() {
        let got = archive.read(handle, &mut bytes[at..]);
        if got <= 0 {
            break;
        }
        at += got as usize;
    }
    archive.close(handle);
    if at != bytes.len() {
        return Err(format!("the movie read {at} of {size} bytes"));
    }
    Ok(bytes)
}

/// The movie's fonts drawn, on a thread of their own: the game's thread that opened the archive
/// goes on at once.
fn draw(movie: Vec<u8>) {
    let started = std::thread::Builder::new()
        .name("romevi-fonts".into())
        .spawn(move || {
            let _ = ATLAS.set(drawn(&movie));
        });
    if let Err(error) = started {
        let _ = ATLAS.set(Err(format!("no thread could draw them ({error})")));
    }
}

/// The movie's fonts drawn, said in the log.
fn drawn(movie: &[u8]) -> Result<Atlas, String> {
    let drawn = movie::fonts(movie).and_then(|fonts| atlas::build(&fonts));
    match &drawn {
        Ok(atlas) => tracing::info!(
            "screen text: the game's fonts are read: {} faces at {} px an em on {} pages",
            atlas.faces.len(),
            atlas.faces.first().map_or(0.0, |face| face.em),
            atlas.pages.len()
        ),
        Err(why) => tracing::warn!("screen text: the game's fonts could not be drawn: {why}"),
    }
    drawn
}

/// The drawn fonts, once they are.
pub fn atlas() -> Option<&'static Atlas> {
    ATLAS.get().and_then(|drawn| drawn.as_ref().ok())
}

/// Whether text can be drawn: the fonts are drawn, or may still come (the hook is in).
pub fn possible() -> bool {
    match ATLAS.get() {
        Some(drawn) => drawn.is_ok(),
        None => HOOKED.load(Ordering::Acquire),
    }
}

/// One line on where the fonts are.
pub fn status() -> String {
    match ATLAS.get() {
        Some(Ok(atlas)) => format!(
            "{} faces drawn at {} px an em ({} pages of {} square)",
            atlas.faces.len(),
            atlas.faces.first().map_or(0.0, |face| face.em),
            atlas.pages.len(),
            atlas.side
        ),
        Some(Err(why)) => format!("the game's fonts could not be drawn: {why}"),
        None if !HOOKED.load(Ordering::Acquire) => {
            "the game's fonts are not read on this build".into()
        }
        None => {
            let why = WHY
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone();
            if why.is_empty() {
                "waiting for the game to open its fonts".into()
            } else {
                why
            }
        }
    }
}
