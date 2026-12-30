// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The title's key prompts: the four points through which the framework hands the title its own
//! copy of the icon movie and answers the title's lookups of icon classes
//! (`docs/design/KEY-PROMPTS.md`).
//!
//! - **The movie address pointer** (`+0x62F3388`, data): the UI runtime asks the function it
//!   names for the address of every movie it loads. [`install`] writes [`movie_address`] there,
//!   which calls what was there first (the title's function, or a runtime's hook that calls it).
//!   Kind 0 (the streaming store handed a movie over) gives the handler a copy of the movie; kind
//!   3 (a movie loads another by name) lets the handler answer with a movie of its own, assigned
//!   with the title's string assign function (`+0xEBBA60`).
//! - **`ApplicationDomain.getDefinition(name)`** (`+0x58F2B90`, code): replaced by
//!   [`class_lookup`], which asks the handler for names to try in place of the one asked, and
//!   looks the asked name up as it was when none is found ([`holds_object`]).
//! - **The icons in a line of text** (the call at `+0x2A52FBC`, code): the title makes these itself,
//!   by class name and without `getDefinition`. The call goes to [`make_icon`], which makes the class
//!   the handler names, or the one asked for when that cannot be made.
//!
//! The lookup's entry holds the title's first bytes, or the jump a runtime's own prompt hook
//! wrote there; the framework chains either ([`callhook::chain_detour`]) and stands down on
//! anything else, before writing anything, so the runtime's prompts stay.
//!
//! `ROMEVI_PROMPTS_TRACE=1` logs what the hooks see: each movie request, and each icon class
//! lookup (each name once, then how often each was asked every half minute).
//!
//! The movie request record, the UI string layout, the address text of a movie in memory and the
//! lookup's answer value are ported from VODKA (by skuza, a fork of larp),
//! `crates/larp-game/src/prompts/hook.rs`, which has them from Darner (tyr0nsur/Darner);
//! GPL-3.0-or-later, as ROME VI (`crates/romevi-client/NOTICE.md`).

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::mem::offset_of;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::callhook::{self, Entry};
use crate::image::Image;

/// The pointer through which the UI runtime calls the function that builds a movie's address.
pub const MOVIE_ADDRESS_SLOT: u64 = 0x62F_3388;
/// The function that assigns C text to a UI runtime string.
pub const STRING_ASSIGN: u64 = 0xEB_BA60;
/// The UI runtime's `ApplicationDomain.getDefinition(name)`.
pub const CLASS_LOOKUP: u64 = 0x58F_2B90;
/// Its first instructions: `push rsi; push rdi; push rbx; sub rsp, 0x60`.
pub const CLASS_LOOKUP_ENTRY: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x60];

/// Where the title makes the icon of a control for a line of text, from its class name ...
pub const MAKE_ICON_CALL: u64 = 0x2A5_2FBC;
/// ... by calling this: an instance of a class of the interface's movies, by name.
pub const MAKE_INSTANCE: u64 = 0x59_AB40;

/// The switch that logs what the hooks see.
pub const TRACE: &str = "ROMEVI_PROMPTS_TRACE";

/// The size of the buffer a string's text is read into: text of 511 bytes and its NUL at most.
const TEXT_BUFFER_BYTES: usize = 512;
/// The largest movie a handed-over request copies: the icon movie is 28 KB.
pub const LARGEST_MOVIE_BYTES: usize = 256 << 10;
/// The largest movie a load by name is read to see what it is: a runtime's own copy of the icon
/// movie, carrying every look, is larger than the title's.
pub const LARGEST_SERVED_BYTES: usize = 4 << 20;
/// A UI runtime string is a pointer to a block, with flags in these bits.
const STRING_FLAG_MASK: usize = 3;
/// Where the text starts in a string's block, after a size and a count.
const STRING_TEXT_OFFSET_BYTES: usize = 12;
/// A movie's header: `GFX`, a version and its length.
pub const HEADER_BYTES: usize = 8;

/// A UI runtime string: a pointer to a block, with flags in its low bits.
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
pub struct UiString(pub usize);

/// The start of what the UI runtime passes to describe the movie it wants: the kind of request
/// and the movie's name. The parent's path follows, and is not read.
#[repr(C)]
pub struct Location {
    pub kind: u32,
    pub name: UiString,
}

const _: () = assert!(offset_of!(Location, kind) == 0 && offset_of!(Location, name) == 8);

/// The requests acted on, by the kind the record names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Kind 0: the streaming store has just read the movie into memory.
    HandedOver,
    /// Kind 3: a movie loads another movie by name.
    LoadedByAMovie,
}

impl TryFrom<u32> for Request {
    type Error = u32;

    fn try_from(kind: u32) -> Result<Self, u32> {
        match kind {
            0 => Ok(Self::HandedOver),
            3 => Ok(Self::LoadedByAMovie),
            other => Err(other),
        }
    }
}

/// A movie in memory, as the title's address text names it:
/// `memory:$<address, hex>,<length>,<number>:<tag>`.
#[derive(Debug, PartialEq, Eq)]
pub struct InMemory<'a> {
    pub address: usize,
    pub len: usize,
    pub tag: &'a str,
}

impl<'a> InMemory<'a> {
    /// `None` when the text names no movie, or one shorter than a movie's header or larger than
    /// [`LARGEST_SERVED_BYTES`].
    pub fn parse(text: &'a str) -> Option<Self> {
        let (fields, tag) = text.strip_prefix("memory:$")?.split_once(':')?;
        let mut fields = fields.split(',');
        let address = usize::from_str_radix(fields.next()?, 16).ok()?;
        let len: usize = fields.next()?.parse().ok()?;
        (address != 0 && (HEADER_BYTES..=LARGEST_SERVED_BYTES).contains(&len)).then_some(Self {
            address,
            len,
            tag,
        })
    }
}

/// The address text for a movie of ours, tagged with the name the movie was asked for by. With
/// the store's own tag in the text instead, the title's screen stayed black (measured).
pub fn address_text(movie: &[u8], name: &str) -> Option<CString> {
    CString::new(format!(
        "memory:${:016X},{},0:romevi:{name}",
        movie.as_ptr().addr(),
        movie.len()
    ))
    .ok()
}

/// The text of a UI runtime string, read into a buffer of our own.
pub struct UiText {
    bytes: [u8; TEXT_BUFFER_BYTES],
    len: usize,
}

impl UiText {
    pub fn as_str(&self) -> &str {
        self.bytes
            .get(..self.len)
            .and_then(|text| std::str::from_utf8(text).ok())
            .unwrap_or_default()
    }

    /// The text of `string`. `None` when it is empty, does not fit the buffer with its NUL, or
    /// is not UTF-8.
    ///
    /// # Safety
    /// `string` is a live UI runtime string that no other thread changes.
    pub unsafe fn read(string: UiString) -> Option<Self> {
        let block = string.0 & !STRING_FLAG_MASK;
        if block == 0 {
            return None;
        }
        let from = block.checked_add(STRING_TEXT_OFFSET_BYTES)? as *const u8;
        let mut text = Self {
            bytes: [0; TEXT_BUFFER_BYTES],
            len: 0,
        };
        for at in 0..TEXT_BUFFER_BYTES {
            // SAFETY: the text ends in a NUL, and the read stops at it.
            let byte = unsafe { from.add(at).read() };
            if byte == 0 {
                text.len = at;
                let valid = std::str::from_utf8(text.bytes.get(..at)?).is_ok();
                return (valid && at > 0).then_some(text);
            }
            *text.bytes.get_mut(at)? = byte;
        }
        None
    }
}

/// Whether `header` starts an uncompressed movie `len` bytes long.
pub fn names_movie(header: &[u8; HEADER_BYTES], len: usize) -> bool {
    let [b'G', b'F', b'X', _, length @ ..] = *header else {
        return false;
    };
    usize::try_from(u32::from_le_bytes(length)).is_ok_and(|length| length == len)
}

/// A copy of the movie at `address`, `len` bytes; `None` when its header does not name an
/// uncompressed movie of that length.
///
/// # Safety
/// `address..address + len` is readable for this call.
pub unsafe fn copy_of(address: usize, len: usize) -> Option<Box<[u8]>> {
    if address == 0 || len < HEADER_BYTES {
        return None;
    }
    let from = address as *const u8;
    // SAFETY: the first bytes of the caller's range.
    let header = unsafe { from.cast::<[u8; HEADER_BYTES]>().read_unaligned() };
    if !names_movie(&header, len) {
        return None;
    }
    // SAFETY: the caller's range; the copy is ours, since the store reuses its buffer.
    Some(unsafe { std::slice::from_raw_parts(from, len) }.into())
}

/// What the framework does with the title's movies and lookups; the hooks call it on the UI
/// runtime's threads and never hold a lock of theirs across it.
pub trait Prompts: Sync {
    /// The store has handed over the movie `bytes` (a copy), kept under `tag` at `address`.
    fn handed_over(&self, tag: &str, address: usize, bytes: &[u8]);
    /// A movie loads `name`, and what was there answered with the movie at `memory`: the movie
    /// to answer with instead. `read` copies a movie in memory (address, length), when its
    /// header says it is one.
    fn serve(
        &self,
        name: &str,
        memory: &InMemory,
        read: &dyn Fn(usize, usize) -> Option<Box<[u8]>>,
    ) -> Option<&'static [u8]>;
    /// The class names to try, in order, in place of `name`; the name as asked when neither is
    /// found.
    fn lookup(&self, name: &[u8]) -> [Option<&'static [u8]>; 2];
}

type BuildAddress = unsafe extern "system" fn(*mut c_void, *mut UiString, *const Location);
type AssignString = unsafe extern "system" fn(*mut UiString, *const c_char);
type ClassLookup = unsafe extern "system" fn(usize, usize, *mut u32, *const u8, u32);
/// The movie, the answer, the class name, its constructor's arguments and their count; the last two are 0.
/// Whether it was made.
type MakeInstance =
    unsafe extern "system" fn(usize, usize, *const c_char, usize, u32, u32, usize) -> bool;

/// What the movie address pointer held: the title's function or a runtime's hook.
static NEXT_BUILD: AtomicUsize = AtomicUsize::new(0);
static ASSIGN: AtomicUsize = AtomicUsize::new(0);
/// What the lookup calls to go on: a trampoline into the title's, or a runtime's hook.
static NEXT_LOOKUP: AtomicUsize = AtomicUsize::new(0);
/// The title's function that makes an instance.
static MAKE: AtomicUsize = AtomicUsize::new(0);
static HANDLER: OnceLock<&'static dyn Prompts> = OnceLock::new();
static TRACING: AtomicBool = AtomicBool::new(false);

/// Why the hooks were not placed. Nothing of the title's was left changed.
#[derive(Debug, thiserror::Error)]
pub enum Refused {
    #[error("the hooks are placed already")]
    Placed,
    #[error("the movie address pointer cannot be read")]
    Unreadable,
    #[error("the movie address pointer holds {0:#x}, which is no code")]
    NotCode(u64),
    #[error("the string assign function is not code of the game")]
    Assign,
    #[error("the class lookup's entry holds {0:02x?}: neither the game's bytes nor a known jump")]
    Entry(Vec<u8>),
    #[error(transparent)]
    Hook(#[from] callhook::Error),
}

/// Where the hooks went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    /// The movie address pointer held a runtime's hook (outside the game), now called by ours.
    pub slot_chained: bool,
    /// What the lookup's entry held.
    pub lookup: Entry,
    /// The icons in a line of text are live too; the title's own pictures stay in them otherwise.
    pub in_text: bool,
}

/// Places both hooks, with `handler` answering them; `trace` logs what they see. Every check
/// comes first: on a refusal nothing of the title's is changed. A movie address pointer already
/// written is put back if the lookup cannot be hooked after all.
///
/// # Safety
/// `image` is the supported build, attached before any title thread runs.
pub unsafe fn install(
    image: &Image,
    handler: &'static dyn Prompts,
    trace: bool,
) -> Result<Placed, Refused> {
    if HANDLER.get().is_some() {
        return Err(Refused::Placed);
    }
    let base = image.base as usize;
    let inside = |at: usize| at >= base && ((at - base) as u64) < image.size;
    let slot = image.at(MOVIE_ADDRESS_SLOT);
    let next = image.read_u64(slot).ok_or(Refused::Unreadable)?;
    if next == 0 || !callhook::is_code(next as usize) {
        return Err(Refused::NotCode(next));
    }
    let assign = image.at(STRING_ASSIGN) as usize;
    if !callhook::is_code(assign) {
        return Err(Refused::Assign);
    }
    let entry = image.at(CLASS_LOOKUP) as usize;
    let found = image
        .read::<{ callhook::ENTRY_BYTES }>(entry as u64)
        .ok_or(Refused::Unreadable)?;
    let kind = callhook::classify(entry, &found, &CLASS_LOOKUP_ENTRY)
        .ok_or_else(|| Refused::Entry(found.to_vec()))?;
    if trace {
        tracing::info!(
            "prompts trace: the movie address pointer holds {next:#x} ({}); the class lookup's entry {found:02x?} ({kind:?})",
            if inside(next as usize) {
                "the game's"
            } else {
                "outside the game: a runtime's hook"
            },
        );
    }
    HANDLER.set(handler).map_err(|_| Refused::Placed)?;
    TRACING.store(trace, Ordering::Relaxed);
    NEXT_BUILD.store(next as usize, Ordering::Release);
    ASSIGN.store(assign, Ordering::Release);
    let ours: BuildAddress = movie_address;
    // SAFETY: the game's aligned pointer slot, read above; no title thread runs yet.
    unsafe { callhook::write_slot(slot as usize, ours as usize) }?;
    let lookup: ClassLookup = class_lookup;
    // SAFETY: the supported build's lookup, its entry checked just above; no title thread runs.
    let chained = unsafe {
        callhook::chain_detour(entry, &CLASS_LOOKUP_ENTRY, lookup as usize, &NEXT_LOOKUP)
    };
    if let Err(error) = chained {
        // SAFETY: as above: the value it held goes back.
        let _ = unsafe { callhook::write_slot(slot as usize, next as usize) };
        return Err(error.into());
    }
    Ok(Placed {
        slot_chained: !inside(next as usize),
        lookup: kind,
        in_text: hook_text_icons(image),
    })
}

/// Sends the title's making of the icons in a line of text through [`make_icon`]. Refused (and nothing
/// changed) when the call is not the one expected.
fn hook_text_icons(image: &Image) -> bool {
    let make = image.at(MAKE_INSTANCE) as usize;
    MAKE.store(make, Ordering::Release);
    let ours: MakeInstance = make_icon;
    // SAFETY: the supported build's call, checked before it is written; `make_icon` has the ABI of what it
    // called. No title thread runs yet, as `install` was promised.
    let placed =
        unsafe { callhook::replace_call(image.at(MAKE_ICON_CALL) as usize, make, ours as usize) };
    if let Err(error) = &placed {
        tracing::warn!("prompts: the icons in a line of text keep the game's pictures: {error}");
    }
    placed.is_ok()
}

fn tracing_on() -> bool {
    TRACING.load(Ordering::Relaxed)
}

/// The movie address function, with what was there called first.
extern "system" fn movie_address(this: *mut c_void, out: *mut UiString, location: *const Location) {
    let next = NEXT_BUILD.load(Ordering::Acquire);
    if next == 0 {
        return;
    }
    // SAFETY: what the pointer held, with the UI runtime's own arguments.
    unsafe { std::mem::transmute::<usize, BuildAddress>(next)(this, out, location) };
    if out.is_null() || location.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: the caller's record and answer string, alive for this call.
        unsafe { after_build(out, location) }
    });
}

/// # Safety
/// `out` and `location` are the UI runtime's, alive for the call.
unsafe fn after_build(out: *mut UiString, location: *const Location) {
    // SAFETY: the caller's record and its answer, owned by the caller for this call.
    let (Location { kind, name }, answer) =
        unsafe { (location.read_unaligned(), out.read_unaligned()) };
    // SAFETY: as above.
    let answer = unsafe { UiText::read(answer) };
    if tracing_on() {
        // SAFETY: as above.
        let asked = unsafe { UiText::read(name) };
        let answer = answer.as_ref().map_or("", UiText::as_str);
        tracing::info!(
            "prompts trace: movie request kind {kind}, name {:?}, answer {:?} ({} bytes of text)",
            asked.as_ref().map_or("", UiText::as_str),
            answer.get(..answer.len().min(120)).unwrap_or(""),
            answer.len()
        );
    }
    let (Ok(request), Some(answer), Some(handler)) =
        (Request::try_from(kind), answer, HANDLER.get())
    else {
        return;
    };
    let Some(memory) = InMemory::parse(answer.as_str()) else {
        return;
    };
    match request {
        Request::HandedOver => {
            if memory.len > LARGEST_MOVIE_BYTES {
                return;
            }
            // SAFETY: the store has just read the movie into the bytes it names.
            if let Some(bytes) = unsafe { copy_of(memory.address, memory.len) } {
                handler.handed_over(memory.tag, memory.address, &bytes);
            }
        }
        Request::LoadedByAMovie => {
            // SAFETY: the name in the caller's record.
            let Some(name) = (unsafe { UiText::read(name) }) else {
                return;
            };
            // A movie the answer names: the store's, or a runtime's copy it keeps for good.
            // SAFETY: the bytes the answer names, readable while the movie loads.
            let read = |address, len| unsafe { copy_of(address, len) };
            let Some(movie) = handler.serve(name.as_str(), &memory, &read) else {
                return;
            };
            let Some(text) = address_text(movie, name.as_str()) else {
                return;
            };
            let assign = ASSIGN.load(Ordering::Acquire);
            if assign == 0 {
                return;
            }
            // SAFETY: the title's own string assignment on the answer string, as the function
            // that built it has just assigned it; the text is copied.
            unsafe { std::mem::transmute::<usize, AssignString>(assign)(out, text.as_ptr()) };
            if tracing_on() {
                tracing::info!(
                    "prompts trace: {:?} answered with the framework's icon movie ({} bytes)",
                    name.as_str(),
                    movie.len()
                );
            }
        }
    }
}

/// A UI runtime value, as the lookup answers: its kind in the low 5 bits of the first word, an
/// object's pointer at +0x10.
const VALUE_KIND_MASK: u32 = 0x1F;
const VALUE_OBJECT: u32 = 0xC;
const VALUE_OBJECT_OFFSET_WORDS: usize = 4;

/// Whether the lookup's answer at `out` is a class it found: an object with a pointer.
///
/// # Safety
/// `out` is null or points at a value of at least `VALUE_OBJECT_OFFSET_WORDS + 2` words.
unsafe fn holds_object(out: *const u32) -> bool {
    !out.is_null()
        // SAFETY: a value of the caller's, readable as above.
        && unsafe {
            *out & VALUE_KIND_MASK == VALUE_OBJECT
                && out.add(VALUE_OBJECT_OFFSET_WORDS).cast::<usize>().read_unaligned() != 0
        }
}

/// In place of `ApplicationDomain.getDefinition(name)`: the handler's names first, each kept
/// when the lookup finds a class; the name as asked otherwise.
unsafe extern "system" fn class_lookup(
    vm: usize,
    domain: usize,
    out: *mut u32,
    name: *const u8,
    len: u32,
) {
    // SAFETY: set before the jump to this function was written; the function's ABI.
    let next: ClassLookup = unsafe { std::mem::transmute(NEXT_LOOKUP.load(Ordering::Acquire)) };
    let asked = (!out.is_null() && !name.is_null() && len > 0 && len <= 256)
        // SAFETY: the caller's string data, `len` bytes long, alive for the call.
        .then(|| unsafe { std::slice::from_raw_parts(name, len as usize) });
    if let Some(asked) = asked {
        let alternates = alternates(asked);
        for alternate in alternates.into_iter().flatten() {
            // SAFETY: the title's arguments, with a name of ours that lives as long as the
            // process.
            unsafe { next(vm, domain, out, alternate.as_ptr(), alternate.len() as u32) };
            // SAFETY: `out` is not null, and the lookup has just written its answer there.
            let found = unsafe { holds_object(out) };
            if tracing_on() {
                trace_lookup(asked, Some((alternate, found)));
            }
            if found {
                return;
            }
        }
        if tracing_on() && alternates.iter().all(Option::is_none) {
            trace_lookup(asked, None);
        }
    }
    // SAFETY: the title's own call.
    unsafe { next(vm, domain, out, name, len) }
}

/// In place of the title's making of an instance, for the icon of a control in a line of text: the first of
/// the handler's names that can be made, else the class asked for.
unsafe extern "system" fn make_icon(
    movie: usize,
    out: usize,
    name: *const c_char,
    arguments: usize,
    count: u32,
    flags: u32,
    extra: usize,
) -> bool {
    // SAFETY: set before the call to this function was written; the function's ABI.
    let make: MakeInstance = unsafe { std::mem::transmute(MAKE.load(Ordering::Acquire)) };
    if !name.is_null() {
        // SAFETY: the caller's class name, NUL-terminated and alive for the call.
        let asked = unsafe { CStr::from_ptr(name) }.to_bytes();
        for alternate in alternates(asked).into_iter().flatten() {
            let Ok(ours) = CString::new(alternate) else {
                continue;
            };
            // SAFETY: the title's own call with a class name of ours, which it copies; one it cannot make
            // leaves the answer empty, as before the call.
            let made = unsafe { make(movie, out, ours.as_ptr(), arguments, count, flags, extra) };
            if tracing_on() {
                trace_lookup(asked, Some((alternate, made)));
            }
            if made {
                return true;
            }
        }
    }
    // SAFETY: the title's own call.
    unsafe { make(movie, out, name, arguments, count, flags, extra) }
}

/// The handler's names to try in place of `asked`.
fn alternates(asked: &[u8]) -> [Option<&'static [u8]>; 2] {
    std::panic::catch_unwind(|| {
        HANDLER
            .get()
            .map_or([None, None], |handler| handler.lookup(asked))
    })
    .unwrap_or([None, None])
}

/// What the trace has counted since its last summary.
#[derive(Default)]
struct Counts {
    seen: HashMap<Vec<u8>, u64>,
    since: Option<Instant>,
}

static COUNTS: Mutex<Option<Counts>> = Mutex::new(None);

/// How often the lookups counted are summed up in the log.
const SUMMARY_EVERY: Duration = Duration::from_secs(30);

/// Traces a lookup of an icon class or a name of ours: logged the first time, counted after;
/// `tried` is the name tried in its place and whether it was found.
fn trace_lookup(asked: &[u8], tried: Option<(&[u8], bool)>) {
    let ours = asked.starts_with(b"romevi_");
    if !ours && !asked.windows(12).any(|w| w == b"Main_Button_") {
        return;
    }
    let Ok(mut guard) = COUNTS.lock() else {
        return;
    };
    let counts = guard.get_or_insert_with(Counts::default);
    let now = Instant::now();
    let since = *counts.since.get_or_insert(now);
    let count = counts.seen.entry(asked.to_vec()).or_insert(0);
    *count += 1;
    let first = *count == 1;
    let summary = (now - since >= SUMMARY_EVERY).then(|| {
        let mut all: Vec<(String, u64)> = counts
            .seen
            .drain()
            .map(|(name, count)| (String::from_utf8_lossy(&name).into_owned(), count))
            .collect();
        all.sort();
        counts.since = Some(now);
        all
    });
    drop(guard);
    if first {
        let asked = String::from_utf8_lossy(asked);
        match tried {
            Some((name, found)) => tracing::info!(
                "prompts trace: lookup {asked:?} tried as {:?}: {}",
                String::from_utf8_lossy(name),
                if found { "found" } else { "not found" }
            ),
            None => tracing::info!("prompts trace: lookup {asked:?} passed on as asked"),
        }
    }
    if let Some(all) = summary {
        tracing::info!(
            "prompts trace: icon lookups in the last {}s: {all:?}",
            SUMMARY_EVERY.as_secs()
        );
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::{CStr, c_char, c_void};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU8, Ordering};

    use super::{
        ASSIGN, HANDLER, InMemory, LARGEST_SERVED_BYTES, Location, MAKE, NEXT_BUILD, NEXT_LOOKUP,
        Prompts, Request, TEXT_BUFFER_BYTES, UiString, UiText, VALUE_OBJECT,
        VALUE_OBJECT_OFFSET_WORDS, address_text, class_lookup, holds_object, make_icon,
        movie_address,
    };

    /// A UI runtime string block: twelve bytes of header, then the text and its NUL, in words so
    /// that it is aligned like the title's.
    fn block(text: &[u8]) -> Vec<u64> {
        let mut bytes = vec![0u8; 12];
        bytes.extend(text);
        bytes.push(0);
        bytes.resize(bytes.len().next_multiple_of(8), 0);
        bytes
            .chunks(8)
            .map(|word| u64::from_le_bytes(word.try_into().unwrap()))
            .collect()
    }

    fn string(block: &[u64]) -> UiString {
        UiString(block.as_ptr().addr())
    }

    #[test]
    fn an_address_in_memory_gives_its_address_length_and_tag() {
        assert_eq!(
            InMemory::parse("memory:$00000000DEADBEEF,300,0:tag-one"),
            Some(InMemory {
                address: 0xDEAD_BEEF,
                len: 300,
                tag: "tag-one",
            })
        );
        for text in [
            "disk:/our/movie",
            "memory:$0000000000000000,10,0:tag",
            "memory:$00000000DEADBEEF,0,0:tag",
            "memory:$00000000DEADBEEF,7,0:tag",
            "memory:$00000000DEADBEEF,ten,0:tag",
            "memory:$00000000DEADBEEF,10,0",
            "memory:$XYZ,10,0:tag",
        ] {
            assert_eq!(InMemory::parse(text), None, "{text}");
        }
        let too_large = format!(
            "memory:$00000000DEADBEEF,{},0:tag",
            LARGEST_SERVED_BYTES + 1
        );
        assert_eq!(InMemory::parse(&too_large), None);
    }

    #[test]
    fn our_address_text_parses_back_to_our_movie() {
        let movie = [1u8; 9];
        let text = address_text(&movie, "our.movie").unwrap();
        assert_eq!(
            InMemory::parse(text.to_str().unwrap()),
            Some(InMemory {
                address: movie.as_ptr().addr(),
                len: 9,
                tag: "romevi:our.movie",
            })
        );
    }

    #[test]
    fn a_string_gives_its_text_whatever_its_flag_bits_and_bad_strings_give_nothing() {
        let block_one = block(b"memory:$1,2,0:tag");
        // SAFETY: the block is ours and ends in a NUL.
        let read = unsafe { UiText::read(UiString(block_one.as_ptr().addr() | 2)) };
        assert_eq!(read.as_ref().map(UiText::as_str), Some("memory:$1,2,0:tag"));
        let empty = block(b"");
        let longest = block(&[b'a'; TEXT_BUFFER_BYTES - 1]);
        let overlong = block(&[b'a'; TEXT_BUFFER_BYTES]);
        // SAFETY: a null string and one past the address space are not read; the blocks are
        // ours, end in a NUL and are read no further than it.
        let read = unsafe {
            [
                UiText::read(UiString(1)).is_some(),
                UiText::read(UiString(usize::MAX)).is_some(),
                UiText::read(string(&empty)).is_some(),
                UiText::read(string(&longest)).is_some(),
                UiText::read(string(&overlong)).is_some(),
            ]
        };
        assert_eq!(read, [false, false, false, true, false]);
    }

    #[test]
    fn only_two_kinds_of_request_are_acted_on() {
        assert_eq!(Request::try_from(0), Ok(Request::HandedOver));
        assert_eq!(Request::try_from(3), Ok(Request::LoadedByAMovie));
        for kind in [1, 2, 4, u32::MAX] {
            assert_eq!(Request::try_from(kind), Err(kind));
        }
    }

    /// A stand-in for what the pointer held: the answer is the string its first argument names.
    unsafe extern "system" fn build_address(
        this: *mut c_void,
        out: *mut UiString,
        _: *const Location,
    ) {
        // SAFETY: the test passes a live answer slot.
        unsafe { out.write(UiString(this.addr())) };
    }

    static ASSIGNED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// A stand-in for the title's string assignment: it records the text.
    unsafe extern "system" fn assign_string(_: *mut UiString, text: *const c_char) {
        // SAFETY: the hook passes NUL-terminated text.
        let text = unsafe { CStr::from_ptr(text) }.to_str().unwrap().to_owned();
        ASSIGNED.lock().unwrap().push(text);
    }

    /// A movie of ours to answer with, and a handler that records what it is given.
    static OURS: [u8; 16] = *b"GFX\x0b\x10\0\0\0our film";
    static HANDED: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());

    struct Fake;

    impl Prompts for Fake {
        fn handed_over(&self, tag: &str, _address: usize, bytes: &[u8]) {
            HANDED.lock().unwrap().push((tag.to_owned(), bytes.len()));
        }
        fn serve(
            &self,
            name: &str,
            memory: &InMemory,
            read: &dyn Fn(usize, usize) -> Option<Box<[u8]>>,
        ) -> Option<&'static [u8]> {
            // Ours only for the movie named "icons", when the answer's bytes are a movie.
            (name == "icons" && read(memory.address, memory.len).is_some()).then_some(&OURS[..])
        }
        fn lookup(&self, name: &[u8]) -> [Option<&'static [u8]>; 2] {
            match name {
                b"asked.Icon" => [Some(b"ours.First"), Some(b"ours.Second")],
                _ => [None, None],
            }
        }
    }

    static FAKE: Fake = Fake;

    fn movie(len: usize) -> Vec<u8> {
        let mut bytes = b"GFX\x0b".to_vec();
        bytes.extend(u32::try_from(len).unwrap().to_le_bytes());
        bytes.resize(len, 0);
        bytes
    }

    fn in_memory(movie: &[u8], tag: &str) -> Vec<u64> {
        block(
            format!(
                "memory:${:016X},{},0:{tag}",
                movie.as_ptr().addr(),
                movie.len()
            )
            .as_bytes(),
        )
    }

    /// Asks the hook as the UI runtime would; the texts it assigned.
    fn ask(kind: u32, name: &[u64], answer: &[u64]) -> Vec<String> {
        let location = Location {
            kind,
            name: string(name),
        };
        let mut out = UiString(0);
        movie_address(
            answer.as_ptr().cast_mut().cast(),
            &raw mut out,
            &raw const location,
        );
        assert_eq!(
            out.0,
            answer.as_ptr().addr(),
            "what was there answered first"
        );
        std::mem::take(&mut *ASSIGNED.lock().unwrap())
    }

    /// The names the stand-in lookup was asked, and which of ours it finds (0: none, 1: the
    /// first, 2: the second).
    static ASKED: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
    static FINDS: AtomicU8 = AtomicU8::new(0);
    const TITLES_CLASS: usize = 0x7171;

    fn value(kind: u32, object: usize) -> [u32; 8] {
        let mut words = [0u32; 8];
        words[0] = kind;
        let pointer = object.to_le_bytes();
        for (word, bytes) in words[VALUE_OBJECT_OFFSET_WORDS..]
            .iter_mut()
            .zip(pointer.chunks(4))
        {
            *word = u32::from_le_bytes(bytes.try_into().unwrap());
        }
        words
    }

    unsafe extern "system" fn stand_in(
        _: usize,
        _: usize,
        out: *mut u32,
        name: *const u8,
        len: u32,
    ) {
        // SAFETY: the name the hook passes, `len` bytes long.
        let name = unsafe { std::slice::from_raw_parts(name, len as usize) }.to_vec();
        let answer = match (name.as_slice(), FINDS.load(Ordering::Relaxed)) {
            (b"ours.First", 1) => value(VALUE_OBJECT, 0x11),
            (b"ours.Second", 2) => value(VALUE_OBJECT, 0x22),
            (b"ours.First" | b"ours.Second", _) => value(VALUE_OBJECT, 0),
            _ => value(VALUE_OBJECT, TITLES_CLASS),
        };
        ASKED.lock().unwrap().push(name);
        // SAFETY: the test's answer buffer, as long as `answer`.
        unsafe { std::ptr::copy_nonoverlapping(answer.as_ptr(), out, answer.len()) };
    }

    fn object(out: &[u32; 8]) -> usize {
        let mut pointer = [0u8; 8];
        for (bytes, word) in pointer.chunks_mut(4).zip(&out[VALUE_OBJECT_OFFSET_WORDS..]) {
            bytes.copy_from_slice(&word.to_le_bytes());
        }
        usize::from_le_bytes(pointer)
    }

    /// The classes the stand-in for the title's making of an instance was asked for.
    static MADE: Mutex<Vec<String>> = Mutex::new(Vec::new());

    /// Makes the one of the handler's classes [`FINDS`] names, and every class of the title's.
    unsafe extern "system" fn make_instance(
        _: usize,
        _: usize,
        name: *const c_char,
        arguments: usize,
        count: u32,
        _: u32,
        _: usize,
    ) -> bool {
        assert_eq!((arguments, count), (3, 1), "the title's own arguments");
        // SAFETY: the hook passes NUL-terminated names.
        let name = unsafe { CStr::from_ptr(name) }.to_str().unwrap().to_owned();
        let made = match name.as_str() {
            "ours.First" => FINDS.load(Ordering::Relaxed) == 1,
            "ours.Second" => FINDS.load(Ordering::Relaxed) == 2,
            _ => true,
        };
        MADE.lock().unwrap().push(name);
        made
    }

    /// One test for the hooks: they share the handler, set once.
    #[test]
    fn the_hooks_ask_the_handler_after_what_was_there_and_fall_back_to_the_title() {
        let _ = HANDLER.set(&FAKE);
        NEXT_BUILD.store(build_address as *const () as usize, Ordering::Release);
        ASSIGN.store(assign_string as *const () as usize, Ordering::Release);
        NEXT_LOOKUP.store(stand_in as *const () as usize, Ordering::Release);

        // A movie handed over is given to the handler, copied; other kinds are not.
        let icons = movie(300);
        let answer = in_memory(&icons, "tag-one");
        let name = block(b"icons");
        assert!(ask(0, &name, &answer).is_empty());
        assert_eq!(
            HANDED.lock().unwrap().as_slice(),
            [("tag-one".to_owned(), 300)]
        );
        assert!(ask(2, &name, &answer).is_empty());
        // Bytes that are not the movie their text says are not given.
        let wrong = in_memory(&movie(300)[..200], "tag-two");
        assert!(ask(0, &name, &wrong).is_empty());
        assert_eq!(HANDED.lock().unwrap().len(), 1);

        // A load by name is answered with the handler's movie, under its name.
        let served = ask(3, &name, &answer);
        assert_eq!(served.len(), 1);
        let ours = InMemory::parse(&served[0]).unwrap();
        assert_eq!((ours.address, ours.len), (OURS.as_ptr().addr(), OURS.len()));
        assert_eq!(ours.tag, "romevi:icons");
        // Another name, or an answer that is not in memory, keeps what was there.
        assert!(ask(3, &block(b"other"), &answer).is_empty());
        assert!(ask(3, &name, &block(b"disk:/icons")).is_empty());

        // Lookups: the handler's names in order, the first found kept; the title's name last.
        for (finds, expected, calls) in [(1, 0x11, 1), (2, 0x22, 2), (0, TITLES_CLASS, 3)] {
            FINDS.store(finds, Ordering::Relaxed);
            ASKED.lock().unwrap().clear();
            let mut out = [0u32; 8];
            let asked = b"asked.Icon";
            // SAFETY: a value of eight words and a name of `asked.len()` bytes.
            unsafe { class_lookup(0, 0, out.as_mut_ptr(), asked.as_ptr(), asked.len() as u32) };
            let names = ASKED.lock().unwrap().clone();
            assert_eq!(names.len(), calls, "{names:?}");
            assert_eq!(object(&out), expected);
            if calls == 3 {
                assert_eq!(names[2], asked);
            }
        }
        // A name the handler has nothing for goes straight on.
        ASKED.lock().unwrap().clear();
        let mut out = [0u32; 8];
        let asked = b"other.Thing";
        // SAFETY: as above.
        unsafe { class_lookup(0, 0, out.as_mut_ptr(), asked.as_ptr(), asked.len() as u32) };
        assert_eq!(ASKED.lock().unwrap().as_slice(), [asked.to_vec()]);

        // The icons in a line of text: the same names, made instead of looked up.
        MAKE.store(make_instance as *const () as usize, Ordering::Release);
        for (finds, name, expected) in [
            (1, c"asked.Icon", &["ours.First"][..]),
            (2, c"asked.Icon", &["ours.First", "ours.Second"]),
            (
                0,
                c"asked.Icon",
                &["ours.First", "ours.Second", "asked.Icon"],
            ),
            (1, c"other.Thing", &["other.Thing"]),
        ] {
            FINDS.store(finds, Ordering::Relaxed);
            MADE.lock().unwrap().clear();
            // SAFETY: the stand-in reads the name only.
            assert!(unsafe { make_icon(1, 2, name.as_ptr(), 3, 1, 0, 0) });
            assert_eq!(MADE.lock().unwrap().as_slice(), expected);
        }
    }

    #[test]
    fn only_an_object_with_a_pointer_counts_as_a_found_class() {
        // SAFETY: null, or values of eight words.
        unsafe {
            assert!(!holds_object(std::ptr::null()));
            assert!(holds_object(value(VALUE_OBJECT, 0x42).as_ptr()));
            assert!(!holds_object(value(VALUE_OBJECT, 0).as_ptr()));
            assert!(!holds_object(value(0, 0x42).as_ptr()));
            assert!(!holds_object(value(VALUE_OBJECT | 0x20, 0).as_ptr()));
        }
    }
}
