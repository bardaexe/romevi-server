// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Just enough of the PE format to find the title's entry point and import slots: in the
//! original executable on disk (file offsets through the section table) or in a mapped image
//! (offsets are addresses). Everything is bounds-checked; a malformed image gives `None`.

/// Where bytes come from: a slice, a file or memory.
pub trait Source {
    /// Fill `out` from `offset`; false when not all of it could be read.
    fn read(&self, offset: u64, out: &mut [u8]) -> bool;
}

impl Source for [u8] {
    fn read(&self, offset: u64, out: &mut [u8]) -> bool {
        let Ok(start) = usize::try_from(offset) else {
            return false;
        };
        match start
            .checked_add(out.len())
            .and_then(|end| self.get(start..end))
        {
            Some(bytes) => {
                out.copy_from_slice(bytes);
                true
            }
            None => false,
        }
    }
}

impl Source for std::fs::File {
    fn read(&self, offset: u64, out: &mut [u8]) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileExt;
            let mut done = 0;
            while done < out.len() {
                match self.seek_read(&mut out[done..], offset + done as u64) {
                    Ok(0) | Err(_) => return false,
                    Ok(n) => done += n,
                }
            }
            true
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            self.read_exact_at(out, offset).is_ok()
        }
    }
}

fn u16_at(source: &(impl Source + ?Sized), offset: u64) -> Option<u16> {
    let mut b = [0; 2];
    source.read(offset, &mut b).then(|| u16::from_le_bytes(b))
}

fn u32_at(source: &(impl Source + ?Sized), offset: u64) -> Option<u32> {
    let mut b = [0; 4];
    source.read(offset, &mut b).then(|| u32::from_le_bytes(b))
}

fn u64_at(source: &(impl Source + ?Sized), offset: u64) -> Option<u64> {
    let mut b = [0; 8];
    source.read(offset, &mut b).then(|| u64::from_le_bytes(b))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub address: u32,
    pub size: u32,
    pub raw: u32,
    pub raw_size: u32,
}

/// The headers of a 64-bit image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pe {
    pub timestamp: u32,
    pub size_of_image: u32,
    /// The entry point's RVA (0 in the runtime's prepared copy, which clears it).
    pub entry: u32,
    pub imports: (u32, u32),
    pub sections: Vec<Section>,
    /// Whether offsets go through the section table (a file) or are RVAs (a mapped image).
    pub file: bool,
}

/// An imported function: by name or by ordinal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Import {
    Name(String),
    Ordinal(u16),
}

/// One import and the slot (its RVA in the import address table) the loader fills.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub dll: String,
    pub import: Import,
    pub slot: u32,
}

const MAX_SECTIONS: u16 = 96;
const MAX_DESCRIPTORS: u32 = 512;
const MAX_THUNKS: u32 = 16384;
const MAX_NAME: usize = 256;

impl Pe {
    /// Parse the headers. `file`: `source` is the file (sections at their raw offsets), else a
    /// mapped image.
    pub fn parse(source: &(impl Source + ?Sized), file: bool) -> Option<Pe> {
        if u16_at(source, 0)? != 0x5A4D {
            return None;
        }
        let pe = u64::from(u32_at(source, 0x3C)?);
        if pe > 0x1000 || u32_at(source, pe)? != 0x4550 {
            return None;
        }
        let machine = u16_at(source, pe + 4)?;
        let count = u16_at(source, pe + 6)?;
        let timestamp = u32_at(source, pe + 8)?;
        let optional_size = u64::from(u16_at(source, pe + 20)?);
        let optional = pe + 24;
        // x86-64, PE32+.
        if machine != 0x8664 || u16_at(source, optional)? != 0x20B || count > MAX_SECTIONS {
            return None;
        }
        let entry = u32_at(source, optional + 16)?;
        let size_of_image = u32_at(source, optional + 56)?;
        let directories = u32_at(source, optional + 108)?;
        let imports = if directories > 1 {
            (
                u32_at(source, optional + 112 + 8)?,
                u32_at(source, optional + 112 + 12)?,
            )
        } else {
            (0, 0)
        };
        let table = optional + optional_size;
        let sections = (0..u64::from(count))
            .map(|i| {
                let at = table + i * 40;
                Some(Section {
                    size: u32_at(source, at + 8)?,
                    address: u32_at(source, at + 12)?,
                    raw_size: u32_at(source, at + 16)?,
                    raw: u32_at(source, at + 20)?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Pe {
            timestamp,
            size_of_image,
            entry,
            imports,
            sections,
            file,
        })
    }

    /// Where `rva` is in the source.
    pub fn offset(&self, rva: u32) -> Option<u64> {
        if !self.file {
            return (rva < self.size_of_image).then_some(u64::from(rva));
        }
        self.sections.iter().find_map(|s| {
            let span = s.size.max(s.raw_size);
            (rva >= s.address && rva - s.address < span && rva - s.address < s.raw_size)
                .then(|| u64::from(s.raw) + u64::from(rva - s.address))
        })
    }

    fn name(&self, source: &(impl Source + ?Sized), rva: u32) -> Option<String> {
        let at = self.offset(rva)?;
        let mut name = Vec::new();
        for i in 0..MAX_NAME as u64 {
            let mut byte = [0];
            if !source.read(at + i, &mut byte) {
                return None;
            }
            if byte[0] == 0 {
                return String::from_utf8(name).ok();
            }
            name.push(byte[0]);
        }
        None
    }

    /// Every import with its slot, from the import directory.
    pub fn import_slots(&self, source: &(impl Source + ?Sized)) -> Option<Vec<Slot>> {
        let (directory, _) = self.imports;
        if directory == 0 {
            return Some(Vec::new());
        }
        let mut slots = Vec::new();
        for index in 0..MAX_DESCRIPTORS {
            let at = self.offset(directory.checked_add(index * 20)?)?;
            let lookup = u32_at(source, at)?;
            let name = u32_at(source, at + 12)?;
            let first = u32_at(source, at + 16)?;
            if name == 0 && first == 0 {
                return Some(slots);
            }
            let dll = self.name(source, name)?;
            let thunks = if lookup != 0 { lookup } else { first };
            for n in 0..MAX_THUNKS {
                let value = u64_at(source, self.offset(thunks.checked_add(n * 8)?)?)?;
                if value == 0 {
                    break;
                }
                let import = if value >> 63 == 1 {
                    Import::Ordinal(value as u16)
                } else {
                    Import::Name(self.name(source, (value as u32).checked_add(2)?)?)
                };
                slots.push(Slot {
                    dll: dll.clone(),
                    import,
                    slot: first.checked_add(n * 8)?,
                });
            }
        }
        None
    }
}

/// The slot of `dll!import` (the DLL's name in any case).
pub fn find(slots: &[Slot], dll: &str, import: &Import) -> Option<u32> {
    slots
        .iter()
        .find(|s| s.dll.eq_ignore_ascii_case(dll) && &s.import == import)
        .map(|s| s.slot)
}

/// A small PE32+ image for tests: two sections, imports of `gameinput.dll` (ordinal 1) and
/// `USER32.dll` (`GetAsyncKeyState`, `ClipCursor`), laid out as a file (`file`) or as mapped.
#[cfg(test)]
pub(crate) fn synthetic(file: bool, entry: u32) -> Vec<u8> {
    let put16 =
        |b: &mut Vec<u8>, at: usize, v: u16| b[at..at + 2].copy_from_slice(&v.to_le_bytes());
    let put32 =
        |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let put64 =
        |b: &mut Vec<u8>, at: usize, v: u64| b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    // .text at RVA 0x1000 (raw 0x400), .rdata at RVA 0x2000 (raw 0x600), image 0x3000.
    let (text_rva, text_raw, data_rva, data_raw) = (0x1000u32, 0x400u32, 0x2000u32, 0x600u32);
    let mut b = vec![0u8; if file { 0x800 } else { 0x3000 }];
    let place = |rva: u32| -> usize {
        if file {
            (rva - data_rva + data_raw) as usize
        } else {
            rva as usize
        }
    };
    put16(&mut b, 0, 0x5A4D);
    put32(&mut b, 0x3C, 0x80);
    put32(&mut b, 0x80, 0x4550);
    put16(&mut b, 0x84, 0x8664);
    put16(&mut b, 0x86, 2);
    put32(&mut b, 0x88, 0x6543_2100);
    put16(&mut b, 0x94, 0xF0);
    let opt = 0x98;
    put16(&mut b, opt, 0x20B);
    put32(&mut b, opt + 16, entry);
    put32(&mut b, opt + 56, 0x3000);
    put32(&mut b, opt + 108, 16);
    // Import directory at .rdata + 0.
    put32(&mut b, opt + 120, data_rva);
    put32(&mut b, opt + 124, 60);
    let table = opt + 0xF0;
    for (i, (name, rva, raw)) in [
        (*b".text\0\0\0", text_rva, text_raw),
        (*b".rdata\0\0", data_rva, data_raw),
    ]
    .into_iter()
    .enumerate()
    {
        let s = table + i * 40;
        b[s..s + 8].copy_from_slice(&name);
        put32(&mut b, s + 8, 0x200);
        put32(&mut b, s + 12, rva);
        put32(&mut b, s + 16, 0x200);
        put32(&mut b, s + 20, raw);
    }
    // .rdata: descriptors (3 × 20, the last empty), lookup tables, IATs, names.
    let d = data_rva;
    let (lookup1, iat1, lookup2, iat2) = (d + 0x40, d + 0x60, d + 0x80, d + 0xA0);
    let (dll1, dll2, f1, f2) = (d + 0x100, d + 0x120, d + 0x140, d + 0x160);
    for (i, (lookup, name, iat)) in [(lookup1, dll1, iat1), (lookup2, dll2, iat2)]
        .into_iter()
        .enumerate()
    {
        let at = place(d) + i * 20;
        put32(&mut b, at, lookup);
        put32(&mut b, at + 12, name);
        put32(&mut b, at + 16, iat);
    }
    put64(&mut b, place(lookup1), 1 << 63 | 1);
    put64(&mut b, place(iat1), 1 << 63 | 1);
    put64(&mut b, place(lookup2), u64::from(f1));
    put64(&mut b, place(lookup2) + 8, u64::from(f2));
    put64(&mut b, place(iat2), u64::from(f1));
    put64(&mut b, place(iat2) + 8, u64::from(f2));
    for (rva, text) in [
        (dll1, &b"gameinput.dll\0"[..]),
        (dll2, b"USER32.dll\0"),
        (f1 + 2, b"GetAsyncKeyState\0"),
        (f2 + 2, b"ClipCursor\0"),
    ] {
        let at = place(rva);
        b[at..at + text.len()].copy_from_slice(text);
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_and_the_import_slots_are_found_in_a_file_and_in_memory() {
        for file in [true, false] {
            let bytes = synthetic(file, 0x1234);
            let pe = Pe::parse(&bytes[..], file).unwrap();
            assert_eq!(pe.entry, 0x1234);
            assert_eq!(pe.size_of_image, 0x3000);
            assert_eq!(pe.timestamp, 0x6543_2100);
            let slots = pe.import_slots(&bytes[..]).unwrap();
            assert_eq!(slots.len(), 3);
            assert_eq!(
                find(&slots, "GAMEINPUT.DLL", &Import::Ordinal(1)),
                Some(0x2060)
            );
            assert_eq!(
                find(&slots, "user32.dll", &Import::Name("ClipCursor".into())),
                Some(0x20A8)
            );
            assert_eq!(find(&slots, "user32.dll", &Import::Ordinal(1)), None);
        }
    }

    #[test]
    fn a_damaged_image_gives_nothing_and_does_not_panic() {
        let bytes = synthetic(true, 0x1000);
        assert!(Pe::parse(&bytes[..0x90], true).is_none());
        let mut wrong = bytes.clone();
        wrong[0x84] = 0x4C; // i386
        assert!(Pe::parse(&wrong[..], true).is_none());
        // A cut file: headers parse, the imports do not.
        let pe = Pe::parse(&bytes[..0x610], true).unwrap();
        assert!(pe.import_slots(&bytes[..0x610]).is_none());
        // Every truncation is refused or parsed, never a panic.
        for end in (0..bytes.len()).step_by(7) {
            if let Some(pe) = Pe::parse(&bytes[..end], true) {
                let _ = pe.import_slots(&bytes[..end]);
            }
        }
    }
}
