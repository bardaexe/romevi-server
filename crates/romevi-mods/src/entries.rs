// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which files of a program's package the framework loads into the game: Windows libraries for this
//! PC, `.dll` or `.asi`, nothing else. A package that needs another loader (scripts, an `.exe`)
//! cannot be used.

/// The most libraries one mod loads.
pub const MAX_ENTRIES: usize = 8;
/// Where a program's header says its PE header is, and what that begins with.
const PE_AT: usize = 0x3C;
const PE_MARK: &[u8] = b"PE\0\0";
/// From the PE header: the machine and the characteristics.
const MACHINE: usize = 4;
const TRAITS: usize = 22;
const X64: u16 = 0x8664;
const IS_LIBRARY: u16 = 0x2000;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EntryProblem {
    #[error("{0} is not in the package")]
    Missing(String),
    #[error("{0} is no .dll or .asi")]
    NotLoadable(String),
    #[error(
        "nothing in it is a .dll or .asi that ROME VI can load; scripts and programs of another loader cannot be used"
    )]
    Nothing,
    #[error("it holds several .dll files ({0}): name the ones to load in entry")]
    Which(String),
    #[error("it loads more than {MAX_ENTRIES} files")]
    TooMany,
}

fn ends(path: &str, extension: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, own)| own.eq_ignore_ascii_case(extension))
}

/// The paths of a package that are loaded, in order: those `wanted` names, else every `.asi`,
/// else its only `.dll`.
pub fn choose(paths: &[String], wanted: &[String]) -> Result<Vec<String>, EntryProblem> {
    if wanted.len() > MAX_ENTRIES {
        return Err(EntryProblem::TooMany);
    }
    if !wanted.is_empty() {
        return wanted.iter().map(|name| named(paths, name)).collect();
    }
    let of = |extension: &str| -> Vec<String> {
        let mut found: Vec<String> = paths
            .iter()
            .filter(|p| ends(p, extension))
            .cloned()
            .collect();
        found.sort();
        found
    };
    let plugins = of("asi");
    if plugins.len() > MAX_ENTRIES {
        return Err(EntryProblem::TooMany);
    }
    if !plugins.is_empty() {
        return Ok(plugins);
    }
    let libraries = of("dll");
    match libraries.len() {
        0 => Err(EntryProblem::Nothing),
        1 => Ok(libraries),
        _ => Err(EntryProblem::Which(libraries.join(", "))),
    }
}

/// The path of the package that `name` means, in any case.
fn named(paths: &[String], name: &str) -> Result<String, EntryProblem> {
    let found = paths
        .iter()
        .find(|path| path.to_lowercase() == name.to_lowercase())
        .ok_or_else(|| EntryProblem::Missing(name.to_owned()))?;
    if ends(found, "dll") || ends(found, "asi") {
        Ok(found.clone())
    } else {
        Err(EntryProblem::NotLoadable(found.clone()))
    }
}

/// Whether `bytes` are a library for 64-bit Windows.
pub fn is_library(bytes: &[u8]) -> bool {
    let word = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let check = || {
        let header = u32::from_le_bytes(bytes.get(PE_AT..PE_AT + 4)?.try_into().ok()?) as usize;
        let marked = bytes.get(header..header.checked_add(4)?)? == PE_MARK;
        let library = word(header + TRAITS)? & IS_LIBRARY != 0;
        Some(bytes.starts_with(b"MZ") && marked && word(header + MACHINE)? == X64 && library)
    };
    check().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn plugins_come_first_then_the_only_library_then_the_owners_word() {
        let both = paths(&["b.asi", "help.dll", "A/a.ASI"]);
        assert_eq!(choose(&both, &[]), Ok(paths(&["A/a.ASI", "b.asi"])));
        assert_eq!(
            choose(&paths(&["menu.dll", "menu.ini"]), &[]),
            Ok(paths(&["menu.dll"]))
        );
        let two = paths(&["a.dll", "b.dll"]);
        assert!(matches!(choose(&two, &[]), Err(EntryProblem::Which(_))));
        assert_eq!(choose(&two, &paths(&["B.DLL"])), Ok(paths(&["b.dll"])));
        assert!(matches!(
            choose(&two, &paths(&["c.dll"])),
            Err(EntryProblem::Missing(_))
        ));
        let script = paths(&["main.lua", "run.exe"]);
        assert_eq!(choose(&script, &[]), Err(EntryProblem::Nothing));
        assert!(matches!(
            choose(&script, &paths(&["run.exe"])),
            Err(EntryProblem::NotLoadable(_))
        ));
    }

    /// The headers of a library and nothing else: it cannot run.
    fn headers(machine: u16, traits: u16) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x80];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[PE_AT] = 0x40;
        bytes[0x40..0x44].copy_from_slice(PE_MARK);
        bytes[0x40 + MACHINE..0x40 + MACHINE + 2].copy_from_slice(&machine.to_le_bytes());
        bytes[0x40 + TRAITS..0x40 + TRAITS + 2].copy_from_slice(&traits.to_le_bytes());
        bytes
    }

    #[test]
    fn only_a_library_for_64_bit_windows_is_loaded() {
        assert!(is_library(&headers(X64, IS_LIBRARY)));
        assert!(!is_library(&headers(0x014C, IS_LIBRARY)));
        assert!(!is_library(&headers(X64, 0)));
        assert!(!is_library(b"MZ"));
        let mut far = headers(X64, IS_LIBRARY);
        far[PE_AT..PE_AT + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!is_library(&far));
    }
}
