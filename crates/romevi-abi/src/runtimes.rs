// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! Which game runtimes ROME VI may be loaded into as a mod, and what each release of them offers:
//! the table both the mod's first DLL and the framework read. A runtime is known by the text its
//! program carries, never by its file name.
//!
//! A release that is not in the table runs with its family's newest row. Whatever the row says, a
//! switch counts only when the program itself names it ([`names`]): a runtime that does not know a
//! switch is never given it.

/// The runtimes whose programs map the title the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// VODKA.
    Vodka,
    /// larp and its other forks.
    Larp,
}

/// The environment switches of a release: read by it once, after its mods are loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    /// Loads mods only from `LARP_MODS_DIR`, not from the program's own `mods` folder.
    pub only_folder: Option<&'static str>,
    /// The store ids of the add-ons the player owns.
    pub owned: Option<&'static str>,
    pub weather_fix: Option<&'static str>,
    pub rain_fix: Option<&'static str>,
    /// Steadier sound: each switch with its value.
    pub steadier_sound: &'static [(&'static str, &'static str)],
}

/// One release of a runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Release {
    pub family: Family,
    pub version: &'static str,
    /// What the program's build mark says, up to its first `-`.
    pub build: &'static str,
    /// The runtime goes on without a mod that does not load.
    pub goes_on_without_a_mod: bool,
    pub switches: Switches,
}

/// The folder a runtime of this family also loads mods from, before its own `mods` folder.
pub const MODS_DIR: &str = "LARP_MODS_DIR";
/// Turns a runtime's mods off.
pub const NO_MODS: &str = "LARP_NO_MODS";
/// Where a runtime of this family keeps the player's saves.
pub const DATA_DIR: &str = "LARP_DATA_DIR";

/// What VODKA's program carries: this, its build and `;`.
const VODKA_MARK: &[u8] = b"VODKA-BUILD-ID:";
/// Every program of the larp family names the title's mapped copy so.
const IMAGE_MARK: &[u8] = b"larp-image-";
/// ROME VI's own game client is of this family too, and attaches the framework itself.
const OWN_MARK: &[u8] = b"romevi_attach_host_v1";
/// The longest build mark read.
const BUILD_MAX: usize = 64;

/// Oldest first within a family. Each row was read from the release's own source and program.
pub const RELEASES: [Release; 2] = [
    Release {
        family: Family::Vodka,
        version: "0.7.3",
        build: "8ae22b02f19c",
        goes_on_without_a_mod: true,
        switches: Switches {
            only_folder: None,
            owned: Some("LARP_OWNED"),
            weather_fix: Some("LARP_WEATHER_FIX"),
            rain_fix: None,
            steadier_sound: &[],
        },
    },
    Release {
        family: Family::Vodka,
        version: "0.9.2",
        build: "91e3fde53d93",
        goes_on_without_a_mod: true,
        switches: Switches {
            only_folder: Some("LARP_MODS_DIR_ONLY"),
            owned: Some("LARP_OWNED"),
            weather_fix: Some("LARP_WEATHER_FIX"),
            rain_fix: Some("LARP_RAIN_FIX"),
            steadier_sound: &[("LARP_AUDIO_BUFFER_MS", "150"), ("LARP_AUDIO_MMCSS", "1")],
        },
    },
];

/// The runtime a program is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    pub release: &'static Release,
    /// The program's build mark, whole.
    pub build: String,
    /// This very release is in the table; else the row is its family's newest.
    pub known: bool,
}

/// Why ROME VI stays idle in a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// ROME VI's own game client, which attaches the framework itself.
    Own,
    /// Of the larp family, but no release of it has been read yet.
    NotVerified(Family),
    /// Not of a family ROME VI knows.
    Unknown,
}

impl Refused {
    /// For the log and the player.
    pub fn words(self) -> &'static str {
        match self {
            Refused::Own => "this is ROME VI's own game client, which needs no mod",
            Refused::NotVerified(_) => "this game runtime has not been checked with ROME VI yet",
            Refused::Unknown => "ROME VI does not support this game runtime",
        }
    }
}

fn find(program: &[u8], text: &[u8]) -> Option<usize> {
    let first = *text.first()?;
    let mut from = 0;
    while let Some(at) = program[from..].iter().position(|&byte| byte == first) {
        let at = from + at;
        if program[at..].starts_with(text) {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// Whether the program names `switch`: a release that does not is never given it.
pub fn names(program: &[u8], switch: &str) -> bool {
    find(program, switch.as_bytes()).is_some()
}

/// Which runtime `program` is, from its bytes (the file, or the image as mapped).
pub fn identify(program: &[u8]) -> Result<Runtime, Refused> {
    if find(program, OWN_MARK).is_some() {
        return Err(Refused::Own);
    }
    let Some(mark) = find(program, VODKA_MARK) else {
        return Err(match find(program, IMAGE_MARK) {
            Some(_) => Refused::NotVerified(Family::Larp),
            None => Refused::Unknown,
        });
    };
    let build: String = program[mark + VODKA_MARK.len()..]
        .iter()
        .take(BUILD_MAX)
        .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'-')
        .map(|&byte| char::from(byte))
        .collect();
    let commit = build.split('-').next().unwrap_or_default();
    let of_family = || {
        RELEASES
            .iter()
            .filter(|release| release.family == Family::Vodka)
    };
    let exact = of_family().find(|release| release.build == commit);
    let release = exact
        .or_else(|| of_family().next_back())
        .ok_or(Refused::NotVerified(Family::Vodka))?;
    Ok(Runtime {
        release,
        known: exact.is_some(),
        build,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(parts: &[&str]) -> Vec<u8> {
        let mut bytes = b"MZ....V.".to_vec();
        for part in parts {
            bytes.extend(part.as_bytes());
            bytes.push(0);
        }
        bytes
    }

    #[test]
    fn a_release_in_the_table_is_known_and_a_newer_one_takes_the_newest_row() {
        let old = identify(&program(&["VODKA-BUILD-ID:8ae22b02f19c-20261214171456;"])).unwrap();
        assert!(old.known);
        assert_eq!(old.release.version, "0.7.3");
        assert_eq!(old.build, "8ae22b02f19c-20261214171456");
        let newer = identify(&program(&["VODKA-BUILD-ID:0123456789ab-20270101000000;"])).unwrap();
        assert!(!newer.known);
        assert_eq!(newer.release, RELEASES.last().unwrap());
    }

    #[test]
    fn our_own_client_and_what_was_never_read_are_left_alone() {
        let own = program(&["VODKA-BUILD-ID:dev;", "romevi_attach_host_v1"]);
        assert_eq!(identify(&own), Err(Refused::Own));
        assert_eq!(
            identify(&program(&["larp-image-"])),
            Err(Refused::NotVerified(Family::Larp))
        );
        assert_eq!(identify(&program(&["a game"])), Err(Refused::Unknown));
        assert_eq!(identify(&[]), Err(Refused::Unknown));
    }

    #[test]
    fn a_switch_counts_only_when_the_program_names_it() {
        let bytes = program(&["LARP_RAIN_FI", "LARP_LARP_OWNED"]);
        assert!(!names(&bytes, "LARP_RAIN_FIX"));
        assert!(names(&bytes, "LARP_OWNED"));
    }

    #[test]
    fn the_rows_go_from_old_to_new_with_one_row_a_build() {
        for pair in RELEASES.windows(2) {
            assert_ne!(pair[0].build, pair[1].build);
            if pair[0].family == pair[1].family {
                assert!(pair[0].version < pair[1].version);
            }
        }
    }
}
