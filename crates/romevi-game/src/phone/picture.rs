// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors: RoxiiCz.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Changed by the ROME VI contributors, 2026: `put`, a picture of the framework's own into the
// store at once, for a sprite, ported from FasterMP's `game_picture.rs` (`put`, pull request
// 132, commit 8b98c837), for the screen text's pages.

//! Pictures of the server's in the game's picture store, for the phone's tiles and Galleries.
//!
//! A picture is a PNG the server sends. It is decoded here, made a texture in a picture
//! dictionary of the game's own kind, and registered in the store under a 64-bit key the UI asks
//! for (a tile's icon field holds such a key). One picture goes in a tick ([`tick`]): decoding
//! and making one is a good part of a frame. A picture stays in the store until the game ends.
//!
//! The UI asks three functions about a key (the asset lookup, whether the image is ready, its
//! natural size); detoured, each answers for our keys (the lookup through the store's own lookup,
//! with the renderer and place it was given) and calls the title's code for every other key. They
//! run on the UI's threads: they read only atomics.
//!
//! Ported from FasterMP's `mods/sixm/src/game_picture.rs` (pull requests #325 and #343, by
//! RoxiiCz), which follows VISE's findings for this build.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use super::code;
use super::home::detour;
use super::{MOST_PICTURES, MOST_SIDE, ui_locked};
use crate::image::{Image, LOWEST_ADDRESS};

/// The store (a static object) and its final vtable: the store is built once it holds it.
const STORE: usize = 0x0AB4_2E88;
const STORE_VTABLE: usize = 0x061C_F7C0;
/// MurmurHash3 x64-128's constants, and the steps of its mixing.
const MURMUR_C1: u64 = 0x87C3_7B91_1142_53D5;
const MURMUR_C2: u64 = 0x4CF5_AD43_2745_937F;
const MURMUR_FMIX1: u64 = 0xFF51_AFD7_ED55_8CCD;
const MURMUR_FMIX2: u64 = 0xC4CE_B9FE_1A85_EC53;
const MURMUR_N1: u64 = 0x52DC_E729;
const MURMUR_N2: u64 = 0x3849_5AB5;
const MURMUR_BLOCK: usize = 16;
const MURMUR_HALF: usize = 8;
/// The bytes of an RGBA pixel.
const RGBA: usize = 4;
/// The texture's format (`DXGI_FORMAT_R8G8B8A8_UNORM`) and the create's fixed arguments as VISE
/// found them.
const FORMAT_RGBA8: u8 = 0x1C;
const CREATE_USAGE: u32 = 2;
const CREATE_BIND: u32 = 8;
const CREATE_EXTRA: usize = 0x30;
/// The dictionary's size, and the store's answer for "no place".
const DICTIONARY_BYTES: u64 = 0x40;
const NO_SLOT: u32 = 0x3F_FFFF;
/// A picture's texture hash is its name's.
fn hash_of(name: &str) -> u32 {
    crate::ui::list_menu::joaat(name)
}

/// The game's key for a picture's name (MurmurHash3 x64-128, its first half, over the name
/// lowered and with `\` as `/`).
pub fn key_for(name: &str) -> u64 {
    fn fmix(mut k: u64) -> u64 {
        k ^= k >> 33;
        k = k.wrapping_mul(MURMUR_FMIX1);
        k ^= k >> 33;
        k = k.wrapping_mul(MURMUR_FMIX2);
        k ^ (k >> 33)
    }
    let bytes: Vec<u8> = name
        .bytes()
        .map(|c| match c {
            b'A'..=b'Z' => c.to_ascii_lowercase(),
            b'\\' => b'/',
            c => c,
        })
        .collect();
    let (mut h1, mut h2) = (0u64, 0u64);
    let (blocks, tail) = bytes.as_chunks::<MURMUR_BLOCK>();
    for block in blocks {
        let (low, high) = block.split_at(MURMUR_HALF);
        let k1 = u64::from_le_bytes(low.try_into().unwrap_or_default());
        let k2 = u64::from_le_bytes(high.try_into().unwrap_or_default());
        h1 ^= k1
            .wrapping_mul(MURMUR_C1)
            .rotate_left(31)
            .wrapping_mul(MURMUR_C2);
        h1 = h1
            .rotate_left(27)
            .wrapping_add(h2)
            .wrapping_mul(5)
            .wrapping_add(MURMUR_N1);
        h2 ^= k2
            .wrapping_mul(MURMUR_C2)
            .rotate_left(33)
            .wrapping_mul(MURMUR_C1);
        h2 = h2
            .rotate_left(31)
            .wrapping_add(h1)
            .wrapping_mul(5)
            .wrapping_add(MURMUR_N2);
    }
    let (mut k1, mut k2) = (0u64, 0u64);
    for (i, &b) in tail.iter().enumerate() {
        if i < MURMUR_HALF {
            k1 |= u64::from(b) << (i * 8);
        } else {
            k2 |= u64::from(b) << ((i - MURMUR_HALF) * 8);
        }
    }
    if tail.len() > MURMUR_HALF {
        h2 ^= k2
            .wrapping_mul(MURMUR_C2)
            .rotate_left(33)
            .wrapping_mul(MURMUR_C1);
    }
    if !tail.is_empty() {
        h1 ^= k1
            .wrapping_mul(MURMUR_C1)
            .rotate_left(31)
            .wrapping_mul(MURMUR_C2);
    }
    let length = bytes.len() as u64;
    h1 ^= length;
    h2 ^= length;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = fmix(h1);
    h2 = fmix(h2);
    h1.wrapping_add(h2)
}

/// A PNG to RGBA8: (width, height, pixels). Each side 1 to [`MOST_SIDE`] pixels.
pub fn decode_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder
        .read_info()
        .map_err(|error| format!("not a PNG: {error}"))?;
    let (width, height) = (reader.info().width, reader.info().height);
    if width == 0 || height == 0 || width > MOST_SIDE || height > MOST_SIDE {
        return Err(format!(
            "{width}x{height}: each side is 1 to {MOST_SIDE} pixels"
        ));
    }
    let mut buffer = vec![0u8; reader.output_buffer_size().ok_or("too large")?];
    let info = reader
        .next_frame(&mut buffer)
        .map_err(|error| format!("PNG: {error}"))?;
    let pixels = (width * height) as usize;
    let rgba = match info.color_type {
        png::ColorType::Rgba => buffer[..pixels * RGBA].to_vec(),
        png::ColorType::Rgb => buffer[..pixels * 3]
            .chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], u8::MAX])
            .collect(),
        png::ColorType::GrayscaleAlpha => buffer[..pixels * 2]
            .chunks(2)
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        png::ColorType::Grayscale => buffer[..pixels]
            .iter()
            .flat_map(|&g| [g, g, g, u8::MAX])
            .collect(),
        other => return Err(format!("PNG colours {other:?} are not read")),
    };
    Ok((width, height, rgba))
}

struct Picture {
    name: String,
    key: u64,
    width: u32,
    height: u32,
    /// The pixels until the picture is in the store.
    pixels: Option<Vec<u8>>,
    /// What happened: none while queued.
    done: Option<Result<(), String>>,
}

static PICTURES: Mutex<Vec<Picture>> = Mutex::new(Vec::new());

fn with<R>(work: impl FnOnce(&mut Vec<Picture>) -> R) -> R {
    work(
        &mut PICTURES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
}

/// The name a picture of the server's has in the store.
fn store_name(name: &str) -> String {
    format!("romevi_phone_{name}")
}

/// The key of the server's picture `name`.
pub(super) fn key_of(name: &str) -> u64 {
    key_for(&store_name(name))
}

/// The picture `name` from a PNG: its key. It goes into the store at a later tick.
pub(super) fn load(name: &str, png: &[u8]) -> Result<u64, String> {
    let full = store_name(name);
    let key = key_for(&full);
    if with(|pictures| pictures.iter().any(|p| p.key == key)) {
        return Ok(key);
    }
    let (width, height, pixels) = decode_png(png)?;
    with(|pictures| {
        if pictures.len() >= MOST_PICTURES {
            return Err(format!("at most {MOST_PICTURES} pictures"));
        }
        pictures.push(Picture {
            name: full,
            key,
            width,
            height,
            pixels: Some(pixels),
            done: None,
        });
        Ok(key)
    })
}

/// Whether the picture `key` is in the game's store.
pub(super) fn ready(key: u64) -> bool {
    with(|pictures| {
        pictures
            .iter()
            .any(|p| p.key == key && matches!(p.done, Some(Ok(()))))
    })
}

/// The texture description the game reads.
#[repr(C)]
struct Desc {
    width: u16,
    height: u16,
    mips: u16,
    unknown6: u8,
    format: u8,
    unknown8: u8,
    unknown9: u8,
    unknown10: u8,
    unknown11: u8,
    flags12: u8,
    /// Bit 1 keeps the texture to a few formats (not RGBA8): always 0.
    flags13: u8,
    reserved: [u8; 2],
}

#[repr(C)]
struct Source {
    pixels: *const u8,
    size: u64,
    reserved: [u64; 3],
}

type Create = extern "system" fn(
    u64,
    *const Desc,
    u32,
    u32,
    *const Source,
    u32,
    u8,
    *mut u8,
    u64,
    usize,
) -> usize;

/// Puts one picture into the store, the UI lock held. Ok(false): its key was there already.
fn insert(base: usize, picture: &Picture, pixels: &[u8]) -> Result<bool, String> {
    let store = base + STORE;
    let at = |code: &crate::ui::code::Code| base + code.rva as usize;
    // SAFETY: the title's functions (checked), with the signatures VISE found, on the script's
    // thread with the UI lock held.
    unsafe {
        let key_exists: extern "system" fn(usize, u64) -> u8 =
            std::mem::transmute(at(&code::KEY_EXISTS));
        if key_exists(store, picture.key) & 1 != 0 {
            return Ok(false);
        }
        let create: Create = std::mem::transmute(at(&code::CREATE_TEXTURE));
        let allocate: extern "system" fn(u64) -> usize = std::mem::transmute(at(&code::ALLOCATE));
        let make: extern "system" fn(usize) -> usize =
            std::mem::transmute(at(&code::MAKE_DICTIONARY));
        let add: extern "system" fn(usize, u32, usize) -> u8 =
            std::mem::transmute(at(&code::ADD_TEXTURE));
        let register: extern "system" fn(*mut usize, *mut u32, u64, usize) =
            std::mem::transmute(at(&code::REGISTER_DICTIONARY));
        let release: extern "system" fn(usize) = std::mem::transmute(at(&code::RELEASE_TEXTURE));
        let desc = Desc {
            width: picture.width as u16,
            height: picture.height as u16,
            mips: 1,
            unknown6: 1,
            format: FORMAT_RGBA8,
            unknown8: u8::MAX,
            unknown9: 0,
            unknown10: 1,
            unknown11: 0,
            flags12: 0,
            flags13: 0,
            reserved: [0; 2],
        };
        let source = Source {
            pixels: pixels.as_ptr(),
            size: pixels.len() as u64,
            reserved: [0; 3],
        };
        let mut extra = [0u8; CREATE_EXTRA];
        let texture = create(
            0,
            &desc,
            0,
            CREATE_USAGE,
            &source,
            CREATE_BIND,
            0,
            extra.as_mut_ptr(),
            0,
            0,
        );
        if texture == 0 {
            return Err("the game made no texture".into());
        }
        let dictionary = allocate(DICTIONARY_BYTES);
        if dictionary == 0 {
            release(texture);
            return Err("no memory for a picture dictionary".into());
        }
        make(dictionary);
        let hash = hash_of(&picture.name);
        if add(dictionary, hash, texture) & 1 == 0 {
            // The empty dictionary stays: a small leak, not a fault.
            release(texture);
            return Err("the dictionary took no texture".into());
        }
        let mut store_slot = store;
        let mut slot = NO_SLOT;
        register(&mut store_slot, &mut slot, picture.key, dictionary);
        if slot == NO_SLOT {
            return Err("no place in the picture store".into());
        }
    }
    Ok(true)
}

/// A picture of the framework's own (not the server's) into the store now, under `name`: its key
/// and its texture's hash, as a sprite names them. It needs none of the UI's detours below. On
/// the framework's script thread.
pub(super) fn put(
    image: &Image,
    name: &str,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(u64, u32), String> {
    let sized = width > 0 && height > 0 && width <= MOST_SIDE && height <= MOST_SIDE;
    if !sized || pixels.len() != (width * height) as usize * RGBA {
        return Err("a picture's pixels and size do not agree".into());
    }
    if !code::all_hold(image, &code::STORE_PUTS) {
        return Err("the picture store's functions are not as expected".into());
    }
    if !store_built(image) {
        return Err("the picture store is not built yet".into());
    }
    let picture = Picture {
        name: name.to_owned(),
        key: key_for(name),
        width,
        height,
        pixels: None,
        done: None,
    };
    match ui_locked(|base| insert(base, &picture, pixels)) {
        Some(made) => made.map(|_| (picture.key, hash_of(name))),
        None => Err("the UI lock faulted".into()),
    }
}

/// Whether the store is built: it holds its final vtable.
pub(super) fn store_built(image: &Image) -> bool {
    image.read_u64(image.at(STORE as u64)) == Some(image.at(STORE_VTABLE as u64))
}

/// Each frame: the next queued picture into the store.
pub(super) fn tick(image: &Image) {
    if !store_built(image) {
        return;
    }
    let next = with(|pictures| {
        let picture = pictures.iter_mut().find(|p| p.done.is_none())?;
        let pixels = picture.pixels.take().unwrap_or_default();
        Some((
            Picture {
                name: picture.name.clone(),
                key: picture.key,
                width: picture.width,
                height: picture.height,
                pixels: None,
                done: None,
            },
            pixels,
        ))
    });
    let Some((picture, pixels)) = next else {
        return;
    };
    let result = match ui_locked(|base| insert(base, &picture, &pixels)) {
        Some(Ok(_)) => {
            show(&picture);
            Ok(())
        }
        Some(Err(error)) => Err(error),
        None => Err("the UI lock faulted".to_owned()),
    };
    if let Err(error) = &result {
        tracing::warn!("phone: picture {} not made: {error}", picture.name);
    }
    with(|pictures| {
        if let Some(queued) = pictures.iter_mut().find(|p| p.key == picture.key) {
            queued.done = Some(result);
        }
    });
}

// ---- the UI finds our pictures ---------------------------------------------------------------

/// Our pictures in the store, for the detours: key, texture hash, width << 16 | height.
static SHOWN: [(AtomicU64, AtomicU32, AtomicU32); MOST_PICTURES] =
    [const { (AtomicU64::new(0), AtomicU32::new(0), AtomicU32::new(0)) }; MOST_PICTURES];
/// The bits of [`SHOWN`]'s size word that hold the height.
const SIZE_SHIFT: u32 = 16;
const HEIGHT_MASK: u32 = 0xFFFF;
static BASE: AtomicUsize = AtomicUsize::new(0);
static TRAMPOLINES: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
/// The UI's context (its renderer at +0x18), its data (flags at +0x10), and an image reference
/// (its key at +8).
const CONTEXT_RENDERER: usize = 0x18;
const DATA_FLAGS: usize = 0x10;
const REFERENCE_KEY: usize = 8;

/// A square picture the game made itself and keeps under a key, with its texture's name: the UI asks for
/// a key alone and finds only textures named as the key's own dictionary is.
static LENT: (AtomicU64, AtomicU32) = (AtomicU64::new(0), AtomicU32::new(0));
/// The side the UI hears of it: it only takes the shape from that.
const LENT_SIDE: u32 = 256;

/// The UI finds the game's own picture `key` by its `texture` from now; none: no such one any more.
pub(super) fn lend(picture: Option<(u64, u32)>) {
    LENT.0.store(0, Ordering::Release);
    if let Some((key, texture)) = picture {
        LENT.1.store(texture, Ordering::Release);
        LENT.0.store(key, Ordering::Release);
    }
}

fn shown(key: u64) -> Option<(u32, u32, u32)> {
    if key == 0 {
        return None;
    }
    if LENT.0.load(Ordering::Acquire) == key {
        return Some((LENT.1.load(Ordering::Acquire), LENT_SIDE, LENT_SIDE));
    }
    SHOWN
        .iter()
        .find(|slot| slot.0.load(Ordering::Acquire) == key)
        .map(|slot| {
            let size = slot.2.load(Ordering::Acquire);
            (
                slot.1.load(Ordering::Acquire),
                size >> SIZE_SHIFT,
                size & HEIGHT_MASK,
            )
        })
}

fn show(picture: &Picture) {
    if SHOWN
        .iter()
        .any(|slot| slot.0.load(Ordering::Acquire) == picture.key)
    {
        return;
    }
    if let Some(slot) = SHOWN
        .iter()
        .find(|slot| slot.0.load(Ordering::Acquire) == 0)
    {
        slot.1.store(hash_of(&picture.name), Ordering::Release);
        slot.2.store(
            picture.width << SIZE_SHIFT | picture.height,
            Ordering::Release,
        );
        slot.0.store(picture.key, Ordering::Release);
    }
}

fn plausible(address: usize) -> bool {
    address as u64 >= LOWEST_ADDRESS
}

extern "system" fn asset(context: usize, data: usize, key: u64, place: usize) -> usize {
    if let Some((hash, _, _)) = shown(key)
        && plausible(context)
        && plausible(data)
        && plausible(place)
    {
        // SAFETY: the UI's own arguments: its context, its data and the place (four floats).
        let (renderer, flags, rect) = unsafe {
            (
                ((context + CONTEXT_RENDERER) as *const usize).read_unaligned(),
                ((data + DATA_FLAGS) as *const u32).read_unaligned(),
                (place as *const [f32; 4]).read_unaligned(),
            )
        };
        if renderer != 0 {
            #[repr(C, align(16))]
            struct Rect([f32; 4]);
            let rect = Rect(rect);
            // SAFETY: the store's lookup (checked), with VISE's signature.
            let lookup: extern "system" fn(usize, u32, u64, u32, *const f32) -> usize = unsafe {
                std::mem::transmute(BASE.load(Ordering::Acquire) + code::STORE_LOOKUP.rva as usize)
            };
            let got = lookup(renderer, flags, key, hash, rect.0.as_ptr());
            if got != 0 {
                return got;
            }
        }
    }
    // SAFETY: the trampoline runs the title's lookup.
    let original: extern "system" fn(usize, usize, u64, usize) -> usize =
        unsafe { std::mem::transmute(TRAMPOLINES[0].load(Ordering::Acquire)) };
    original(context, data, key, place)
}

extern "system" fn ready_test(reference: usize) -> u8 {
    if plausible(reference) {
        // SAFETY: the UI's image reference; its key sits at +8.
        let key = unsafe { ((reference + REFERENCE_KEY) as *const u64).read_unaligned() };
        if shown(key).is_some() {
            return 1;
        }
    }
    // SAFETY: the trampoline runs the title's test.
    let original: extern "system" fn(usize) -> u8 =
        unsafe { std::mem::transmute(TRAMPOLINES[1].load(Ordering::Acquire)) };
    original(reference)
}

extern "system" fn size(out: *mut f32, key: u64) {
    if !out.is_null()
        && let Some((_, width, height)) = shown(key)
    {
        // SAFETY: the UI's two floats for the size.
        unsafe {
            out.write_unaligned(width as f32);
            out.add(1).write_unaligned(height as f32);
        }
        return;
    }
    // SAFETY: the trampoline runs the title's size.
    let original: extern "system" fn(*mut f32, u64) =
        unsafe { std::mem::transmute(TRAMPOLINES[2].load(Ordering::Acquire)) };
    original(out, key)
}

/// The three detours. At attach only, once the functions were checked.
pub(super) fn install(image: &Image) -> Result<(), String> {
    BASE.store(image.base as usize, Ordering::Release);
    let hooks = [
        (code::ASSET, asset as *const () as usize),
        (code::READY_TEST, ready_test as *const () as usize),
        (code::SIZE, size as *const () as usize),
    ];
    for ((hook, replacement), trampoline) in hooks.iter().zip(&TRAMPOLINES) {
        detour(image, hook, *replacement, trampoline)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_the_game_made_is_found_by_its_textures_name() {
        const KEY: u64 = 0x5EED;
        lend(Some((KEY, 77)));
        assert_eq!(shown(KEY), Some((77, LENT_SIDE, LENT_SIDE)));
        assert_eq!(shown(KEY + 1), None);
        lend(None);
        assert_eq!(shown(KEY), None);
        assert_eq!(shown(0), None);
    }
}
