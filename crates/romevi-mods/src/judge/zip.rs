// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ZIP read strictly. An honest package has one list of entries, each entry where the list says
//! it is and nothing between them; what two readers could understand differently is refused, so
//! that what was judged is what is unpacked. Sizes are counted while unpacking, never believed.

use flate2::Crc;
use flate2::read::DeflateDecoder;
use std::io::Read;

use super::names::Paths;
use super::{Budget, Refusal};

/// What an entry's own header, the list's header and the end of the list begin with.
const LOCAL: u32 = 0x0403_4b50;
const LISTED: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const DESCRIPTOR: u32 = 0x0807_4b50;
/// Their lengths without names, extra fields and comments.
const LOCAL_LEN: usize = 30;
const LISTED_LEN: usize = 46;
const END_LEN: usize = 22;
/// An entry's sizes written after it: with and without their mark.
const DESCRIPTOR_LEN: usize = 16;
const BARE_DESCRIPTOR_LEN: usize = 12;
/// The general flags: encrypted, sizes after the entry, strong encryption, UTF-8 name, hidden
/// header.
const ENCRYPTED: u16 = 1 | 1 << 6 | 1 << 13;
const SIZES_AFTER: u16 = 1 << 3;
const PATCHED: u16 = 1 << 5;
const UTF8: u16 = 1 << 11;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
/// An extra field that gives the entry another name for some readers (Info-ZIP's Unicode path).
const OTHER_NAME: u16 = 0x7075;
/// The entry was made on a Unix system: its mode is in the attributes' upper half.
const UNIX: u16 = 3;
const MAC: u16 = 19;
const TYPE_MASK: u32 = 0xF000;
const REGULAR: u32 = 0x8000;
const FOLDER: u32 = 0x4000;
/// FILE_ATTRIBUTE_REPARSE_POINT and FILE_ATTRIBUTE_DEVICE: a link or a device on Windows.
const NOT_PLAIN: u32 = 0x400 | 0x40;
/// Values that say "see the 64-bit record", which no package here needs.
const SEE_64: u32 = u32::MAX;
const SEE_64_COUNT: u16 = u16::MAX;
/// An entry that unpacks to more than this many times its packed size is refused, once it is
/// larger than [`RATIO_FROM`].
const MAX_RATIO: u64 = 200;
const RATIO_FROM: u64 = 1 << 20;

/// One entry as the list has it.
#[derive(Clone, Debug)]
pub(super) struct Listed {
    pub path: String,
    pub folder: bool,
    flags: u16,
    method: u16,
    crc: u32,
    packed: u32,
    pub size: u32,
    at: u32,
}

fn dishonest(why: &str) -> Refusal {
    Refusal::Package(why.to_owned())
}

fn short() -> Refusal {
    dishonest("it is cut off or not a real ZIP")
}

fn word(bytes: &[u8], at: usize) -> Result<u16, Refusal> {
    let end = at.checked_add(2).ok_or_else(short)?;
    let two = bytes.get(at..end).ok_or_else(short)?;
    Ok(u16::from_le_bytes([two[0], two[1]]))
}

fn long(bytes: &[u8], at: usize) -> Result<u32, Refusal> {
    let end = at.checked_add(4).ok_or_else(short)?;
    let four = bytes.get(at..end).ok_or_else(short)?;
    Ok(u32::from_le_bytes([four[0], four[1], four[2], four[3]]))
}

/// Where the end record is: the one whose comment reaches exactly to the end, and only one.
fn end_of(bytes: &[u8]) -> Result<usize, Refusal> {
    let last = bytes.len().checked_sub(END_LEN).ok_or_else(short)?;
    let first = last.saturating_sub(usize::from(u16::MAX));
    let mut found = (first..=last).filter(|at| {
        long(bytes, *at).is_ok_and(|mark| mark == END)
            && word(bytes, at + 20)
                .is_ok_and(|comment| at + END_LEN + usize::from(comment) == bytes.len())
    });
    let end = found.next().ok_or_else(short)?;
    if found.next().is_some() {
        return Err(dishonest("it can be read in two ways"));
    }
    Ok(end)
}

/// The extra fields of a header: none may give the entry another name.
fn check_extra(mut extra: &[u8]) -> Result<(), Refusal> {
    // Fewer than four bytes left are padding some tools write.
    while extra.len() >= 4 {
        let (id, length) = (word(extra, 0)?, usize::from(word(extra, 2)?));
        if id == OTHER_NAME {
            return Err(dishonest("an entry in it has two names"));
        }
        extra = extra.get(4 + length..).unwrap_or_default();
    }
    Ok(())
}

/// The entries of the ZIP `bytes`, checked against each other and against their own headers.
pub(super) fn entries(bytes: &[u8], budget: &mut Budget) -> Result<Vec<Listed>, Refusal> {
    let end = end_of(bytes)?;
    let (disk, list_disk) = (word(bytes, end + 4)?, word(bytes, end + 6)?);
    let (here, count) = (word(bytes, end + 8)?, word(bytes, end + 10)?);
    let (length, start) = (long(bytes, end + 12)?, long(bytes, end + 16)?);
    if disk != 0 || list_disk != 0 || here != count || count == SEE_64_COUNT || start == SEE_64 {
        return Err(dishonest("it is split, or larger than a mod may be"));
    }
    let start = start as usize;
    if start.checked_add(length as usize) != Some(end) {
        return Err(dishonest("something is hidden around its list of entries"));
    }
    budget.entries(usize::from(count))?;
    let mut paths = Paths::default();
    let mut listed = Vec::with_capacity(usize::from(count));
    let mut at = start;
    for _ in 0..count {
        let (entry, next) = one_listed(bytes, at, end)?;
        let taken = if entry.folder {
            paths.folder(&entry.path)
        } else {
            paths.file(&entry.path)
        };
        taken.map_err(Refusal::Name)?;
        listed.push(entry);
        at = next;
    }
    if at != end {
        return Err(dishonest("its list of entries is longer than it says"));
    }
    check_places(bytes, &listed, start)?;
    Ok(listed)
}

/// The list's header at `at`, and where the next one starts.
fn one_listed(bytes: &[u8], at: usize, end: usize) -> Result<(Listed, usize), Refusal> {
    if long(bytes, at)? != LISTED {
        return Err(short());
    }
    let flags = word(bytes, at + 8)?;
    let method = word(bytes, at + 10)?;
    let (packed, size) = (long(bytes, at + 20)?, long(bytes, at + 24)?);
    let name_len = usize::from(word(bytes, at + 28)?);
    let extra_len = usize::from(word(bytes, at + 30)?);
    let comment_len = usize::from(word(bytes, at + 32)?);
    let made_by = word(bytes, at + 4)? >> 8;
    let attributes = long(bytes, at + 38)?;
    let place = long(bytes, at + 42)?;
    if flags & (ENCRYPTED | PATCHED) != 0 {
        return Err(dishonest("it is encrypted"));
    }
    if method != STORED && method != DEFLATED {
        return Err(dishonest("it is packed in a way ROME VI does not read"));
    }
    if [packed, size, place].contains(&SEE_64) || word(bytes, at + 34)? != 0 {
        return Err(dishonest("it is split, or larger than a mod may be"));
    }
    let name_at = at + LISTED_LEN;
    let extra_at = name_at + name_len;
    let next = extra_at + extra_len + comment_len;
    if next > end {
        return Err(short());
    }
    check_extra(&bytes[extra_at..extra_at + extra_len])?;
    let path = name(&bytes[name_at..extra_at], flags)?;
    let folder = path.ends_with('/');
    let kind = (attributes >> 16) & TYPE_MASK;
    let special = (matches!(made_by, UNIX | MAC)
        && kind != 0
        && kind != if folder { FOLDER } else { REGULAR })
        || attributes & NOT_PLAIN != 0;
    if special {
        return Err(dishonest(
            "it holds a link or something else that is no file",
        ));
    }
    if folder && (size != 0 || packed > 2) {
        return Err(dishonest("a folder in it has a content"));
    }
    let entry = Listed {
        path: path.trim_end_matches('/').to_owned(),
        folder,
        flags,
        method,
        crc: long(bytes, at + 16)?,
        packed,
        size,
        at: place,
    };
    Ok((entry, next))
}

/// An entry's name: UTF-8, and said to be when it is more than plain letters.
fn name(bytes: &[u8], flags: u16) -> Result<String, Refusal> {
    if !bytes.is_ascii() && flags & UTF8 == 0 {
        return Err(dishonest("a name in it can be read in two ways"));
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| dishonest("a name in it is not text"))
}

/// Where an entry's packed bytes are, its own header checked against the list's.
fn content(bytes: &[u8], entry: &Listed) -> Result<std::ops::Range<usize>, Refusal> {
    let at = entry.at as usize;
    if long(bytes, at)? != LOCAL {
        return Err(short());
    }
    let after = entry.flags & SIZES_AFTER != 0;
    let same = |ours: u32, theirs: u32| ours == theirs || (after && ours == 0);
    let name_len = usize::from(word(bytes, at + 26)?);
    let extra_len = usize::from(word(bytes, at + 28)?);
    let name_at = at + LOCAL_LEN;
    let from = name_at + name_len + extra_len;
    let to = from + entry.packed as usize;
    let header = bytes.get(name_at..from).ok_or_else(short)?;
    let own = std::str::from_utf8(&header[..name_len]).unwrap_or_default();
    let agrees = word(bytes, at + 6)? == entry.flags
        && word(bytes, at + 8)? == entry.method
        && same(long(bytes, at + 14)?, entry.crc)
        && same(long(bytes, at + 18)?, entry.packed)
        && same(long(bytes, at + 22)?, entry.size)
        && own.trim_end_matches('/') == entry.path
        && own.ends_with('/') == entry.folder;
    if !agrees {
        return Err(dishonest("its list and its entries disagree"));
    }
    check_extra(&header[name_len..])?;
    if to > bytes.len() {
        return Err(short());
    }
    Ok(from..to)
}

/// The entries lie one after the other from the first byte to the list, with nothing between.
fn check_places(bytes: &[u8], listed: &[Listed], list: usize) -> Result<(), Refusal> {
    let mut by_place: Vec<&Listed> = listed.iter().collect();
    by_place.sort_by_key(|entry| entry.at);
    let mut expected = 0usize;
    for entry in by_place {
        if entry.at as usize != expected {
            return Err(dishonest("something is hidden between its entries"));
        }
        let end = content(bytes, entry)?.end;
        expected = if entry.flags & SIZES_AFTER == 0 {
            end
        } else {
            after_descriptor(bytes, entry, end)?
        };
    }
    if expected != list {
        return Err(dishonest("something is hidden between its entries"));
    }
    Ok(())
}

/// The sizes written after an entry, the same as the list's; where the next entry starts.
fn after_descriptor(bytes: &[u8], entry: &Listed, at: usize) -> Result<usize, Refusal> {
    let says = |at: usize| -> Result<bool, Refusal> {
        Ok(long(bytes, at)? == entry.crc
            && long(bytes, at + 4)? == entry.packed
            && long(bytes, at + 8)? == entry.size)
    };
    if long(bytes, at)? == DESCRIPTOR && says(at + 4)? {
        return Ok(at + DESCRIPTOR_LEN);
    }
    if says(at)? {
        return Ok(at + BARE_DESCRIPTOR_LEN);
    }
    Err(dishonest("its list and its entries disagree"))
}

/// The unpacked bytes of `entry`: exactly as long as listed, with the listed checksum, and within
/// what `budget` still has.
pub(super) fn read(bytes: &[u8], entry: &Listed, budget: &mut Budget) -> Result<Vec<u8>, Refusal> {
    let packed = &bytes[content(bytes, entry)?];
    let size = u64::from(entry.size);
    if size > RATIO_FROM && size / MAX_RATIO > u64::from(entry.packed) {
        return Err(dishonest("it unpacks to far more than it holds"));
    }
    budget.bytes(size)?;
    let mut unpacked = Vec::new();
    if entry.method == STORED {
        unpacked.extend_from_slice(packed);
    } else {
        let mut decoder = DeflateDecoder::new(packed);
        // One byte more than listed shows an entry that says less than it holds.
        (&mut decoder)
            .take(size + 1)
            .read_to_end(&mut unpacked)
            .map_err(|_| dishonest("an entry in it is broken"))?;
        if decoder.total_in() != packed.len() as u64 {
            return Err(dishonest("something is hidden behind an entry"));
        }
    }
    let mut crc = Crc::new();
    crc.update(&unpacked);
    if unpacked.len() as u64 != size || crc.sum() != entry.crc {
        return Err(dishonest("an entry in it is not what its list says"));
    }
    Ok(unpacked)
}
