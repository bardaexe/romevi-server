// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A program's package opened: its hash first, then a strict look, then its files in memory.

use romevi_mods::entries::{choose, is_library};
use romevi_mods::judge::{Entry, MAX_UNPACKED, Verdict, judge, unpack};

use super::Program;

/// What a package that is one library alone is called when the server names it nothing.
const ALONE: &str = "mod.dll";
/// What a package with entries is called: the server names the files in it, not itself.
const PACKED: &str = "mod.zip";
/// The first bytes of a library.
const LIBRARY_MARK: &[u8] = b"MZ";

/// The files of a program and the paths among them that are loaded.
#[derive(Debug)]
pub(super) struct Opened {
    pub files: Vec<Entry>,
    pub entries: Vec<String>,
}

/// `bytes` as the package of `program`; refused unless it is that very package, honest, and holds
/// something the game can load.
pub(super) fn open(program: &Program, bytes: &[u8]) -> Result<Opened, String> {
    if romevi_mods::sha256(bytes) != program.sha256 {
        return Err("its file is not the one the server chose and you allowed".into());
    }
    let name = if bytes.starts_with(LIBRARY_MARK) {
        program.entry.first().map_or(ALONE, String::as_str)
    } else {
        PACKED
    };
    if let Verdict::Refused(why) = judge(name, bytes, MAX_UNPACKED).verdict {
        return Err(why);
    }
    let files = unpack(name, bytes, MAX_UNPACKED).map_err(|why| why.to_string())?;
    let paths: Vec<String> = files.iter().map(|file| file.path.clone()).collect();
    let entries = choose(&paths, &program.entry).map_err(|why| why.to_string())?;
    let loadable = |path: &String| {
        let file = files.iter().find(|file| file.path == *path);
        file.is_some_and(|file| is_library(&file.bytes))
    };
    if let Some(odd) = entries.iter().find(|path| !loadable(path)) {
        return Err(format!("{odd} is no library for 64-bit Windows"));
    }
    Ok(Opened { files, entries })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The headers of a library for 64-bit Windows, and nothing that runs.
    fn library() -> Vec<u8> {
        let mut bytes = vec![0u8; 0x80];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3C] = 0x40;
        bytes[0x40..0x46].copy_from_slice(b"PE\0\0\x64\x86");
        bytes[0x40 + 23] = 0x20;
        bytes
    }

    fn program(bytes: &[u8], entry: &[&str]) -> Program {
        Program {
            id: "menu".into(),
            name: "Menu".into(),
            version: "1".into(),
            sha256: romevi_mods::sha256(bytes),
            entry: entry.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    #[test]
    fn only_the_allowed_package_is_opened() {
        let bytes = library();
        let opened = open(&program(&bytes, &["menu.asi"]), &bytes).unwrap();
        assert_eq!(opened.entries, ["menu.asi"]);
        assert_eq!(
            open(&program(&bytes, &[]), &bytes).unwrap().entries,
            [ALONE]
        );
        let mut other = bytes.clone();
        other[0x7F] = 1;
        assert!(open(&program(&bytes, &["menu.asi"]), &other).is_err());
    }

    fn crc32(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
                (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg())
            })
        })
    }

    /// A zip of one stored file.
    fn zip_of(name: &str, bytes: &[u8]) -> Vec<u8> {
        let size = (bytes.len() as u32).to_le_bytes();
        let mut about = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0];
        about.extend(crc32(bytes).to_le_bytes());
        about.extend([size, size].concat());
        about.extend((name.len() as u16).to_le_bytes());
        about.extend([0, 0]);
        let mut zip = b"PK\x03\x04".to_vec();
        zip.extend(&about);
        zip.extend(name.as_bytes());
        zip.extend(bytes);
        let list_at = zip.len() as u32;
        zip.extend(b"PK\x01\x02\x14\0");
        zip.extend(&about);
        zip.extend([0; 14]);
        zip.extend(name.as_bytes());
        let list_len = zip.len() as u32 - list_at;
        zip.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
        zip.extend(list_len.to_le_bytes());
        zip.extend(list_at.to_le_bytes());
        zip.extend([0, 0]);
        zip
    }

    /// The server names the library in the package, which is not the package's own name: a zip was
    /// taken for that library, and none was ever loaded.
    #[test]
    fn a_zip_is_opened_whatever_the_server_names_in_it() {
        let zip = zip_of("menu.asi", &library());
        for entry in [&["menu.asi"][..], &[]] {
            let opened = open(&program(&zip, entry), &zip).unwrap();
            assert_eq!(opened.entries, ["menu.asi"]);
            assert_eq!(opened.files[0].bytes, library());
        }
        assert!(open(&program(&zip, &["other.asi"]), &zip).is_err());
    }

    #[test]
    fn a_name_that_leaves_the_folder_or_is_no_library_is_refused() {
        let bytes = library();
        for name in [
            "..\\romevi.dll",
            "../romevi.dll",
            "C:/a.dll",
            "menu.exe",
            "con.dll",
        ] {
            assert!(open(&program(&bytes, &[name]), &bytes).is_err(), "{name}");
        }
        assert!(open(&program(b"MZ", &["menu.asi"]), b"MZ").is_err());
    }
}
