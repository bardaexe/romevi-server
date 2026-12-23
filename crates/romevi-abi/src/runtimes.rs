// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! The game runtimes ROME VI may be loaded into as a mod: everything that is peculiar to one is
//! here and nowhere else, for the mod's first DLL and the framework alike. A [`Family`] says how its
//! programs map the title and where their folders, settings and logs are; a [`Release`] what one
//! version of it can do. Another runtime is another family and its rows. A runtime is known by the
//! text its program carries, never by its file name.
//!
//! A release that is not in the table runs with its family's newest row. Whatever the row says, a
//! switch counts only when the program itself names it ([`names`]): a runtime that does not know a
//! switch is never given it.

/// Runtimes that map the title the same way and read the same variables.
#[derive(Debug, PartialEq, Eq)]
pub struct Family {
    /// What it is called, for the log and the server.
    pub name: &'static str,
    /// The word on the program's command line that the game executable follows.
    pub run: &'static str,
    /// How the name of the title's mapped copy begins, before [`IMAGE_DIGITS`] of the executable's
    /// BLAKE3 and `.dll`; in lower case.
    pub image_prefix: &'static str,
    /// Its own mods folder, beside its program.
    pub mods: &'static str,
    /// The variable that names another folder it loads mods from, before its own.
    pub mods_variable: &'static str,
    /// The variable that turns its mods off.
    pub no_mods_variable: &'static str,
    /// The variable that names the folder of the player's saves and settings.
    pub data_variable: &'static str,
    /// Its settings file, in that folder.
    pub settings_file: [&'static str; 2],
    /// The variable that names the file its log also goes to.
    pub log_variable: &'static str,
    /// The variables that name the player's keys file, and the look of the key prompts.
    pub bindings_variable: &'static str,
    pub prompts_variable: &'static str,
    pub paper_white: PaperWhite,
    /// The key of its own menu, as Windows numbers keys.
    pub menu_key: u32,
    /// The modules it loads itself, by name in lower case, then by how the name begins.
    pub modules: &'static [&'static str],
    pub module_starts: &'static [&'static str],
}

/// Where the brightness of white in HDR is said, in nits.
#[derive(Debug, PartialEq, Eq)]
pub struct PaperWhite {
    pub variable: &'static str,
    /// The key in [`Family::settings_file`].
    pub key: &'static str,
    /// When neither says one.
    pub default: u16,
}

/// How many hex digits of the executable's BLAKE3 the title's mapped copy is named with.
pub const IMAGE_DIGITS: usize = 16;

/// VODKA, read from the source and the programs of the releases below.
pub static VODKA: Family = Family {
    name: "VODKA",
    run: "run",
    image_prefix: "larp-image-",
    mods: "mods",
    mods_variable: "LARP_MODS_DIR",
    no_mods_variable: "LARP_NO_MODS",
    data_variable: "LARP_DATA_DIR",
    settings_file: ["7952987A", "settings.ini"],
    log_variable: "LARP_LOG_FILE",
    bindings_variable: "LARP_MNK_BINDINGS",
    prompts_variable: "LARP_PROMPTS",
    paper_white: PaperWhite {
        variable: "LARP_HDR_PAPER_WHITE",
        key: "hdr_paper_white",
        default: 150,
    },
    // F10.
    menu_key: 0x79,
    modules: &[
        "d3dcompiler_47.dll",
        "sdl3.dll",
        "mfgunlocker.dll",
        "d3d12core.dll",
        "d3d12sdklayers.dll",
    ],
    module_starts: &[
        "larp-image-",
        "sl.",
        "nvngx",
        "amd_fidelityfx",
        "ffx_",
        "libxess",
    ],
};

/// The family ROME VI's own game client is of.
pub static OWN_CLIENT: &Family = &VODKA;

/// The environment switches of a release: read by it once, after its mods are loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    /// Loads mods only from the folder [`Family::mods_variable`] names, not from the program's own `mods` folder.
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
    pub family: &'static Family,
    pub version: &'static str,
    /// What the program's build mark says, up to its first `-`.
    pub build: &'static str,
    /// The runtime goes on without a mod that does not load.
    pub goes_on_without_a_mod: bool,
    pub switches: Switches,
}

/// What VODKA's program carries: this, its build and `;`.
const VODKA_MARK: &[u8] = b"VODKA-BUILD-ID:";
/// Every program of the larp family names the title's mapped copy so.
const IMAGE_MARK: &[u8] = b"larp-image-";
/// ROME VI's own game client is of this family too, and attaches the framework itself.
const OWN_MARK: &[u8] = b"romevi_attach_host_v1";
/// The longest build mark read.
const BUILD_MAX: usize = 64;

/// Oldest first within a family. Each row was read from the release's own source and program.
pub static RELEASES: [Release; 2] = [
    Release {
        family: &VODKA,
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
        family: &VODKA,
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

impl Runtime {
    /// Its name and version, for the log and the server.
    pub fn name(&self) -> String {
        format!("{} {}", self.release.family.name, self.release.version)
    }
}

impl Family {
    /// The name of the title's mapped copy, for the game executable with this BLAKE3.
    pub fn image_name(&self, blake3: &[u8; 32]) -> String {
        let digits: String = blake3.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("{}{}.dll", self.image_prefix, &digits[..IMAGE_DIGITS])
    }

    /// Whether a module of this name, in lower case, is one it loads itself.
    pub fn loads(&self, module: &str) -> bool {
        self.modules.contains(&module) || self.module_starts.iter().any(|s| module.starts_with(s))
    }
}

/// Why ROME VI stays idle in a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// ROME VI's own game client, which attaches the framework itself.
    Own,
    /// It maps the title as a family here does, but no release of it has been read yet.
    NotVerified,
    /// Not of a family ROME VI knows.
    Unknown,
}

impl Refused {
    /// For the log and the player.
    pub fn words(self) -> &'static str {
        match self {
            Refused::Own => "this is ROME VI's own game client, which needs no mod",
            Refused::NotVerified => "this game runtime has not been checked with ROME VI yet",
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
            Some(_) => Refused::NotVerified,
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
    let of_family = || RELEASES.iter().filter(|release| release.family == &VODKA);
    let exact = of_family().find(|release| release.build == commit);
    let release = exact
        .or_else(|| of_family().next_back())
        .ok_or(Refused::NotVerified)?;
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
            Err(Refused::NotVerified)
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
    fn a_family_names_the_title_and_its_own_modules() {
        let mut hash = [0; 32];
        hash[..8].copy_from_slice(&[0xb9, 0x9f, 0x87, 0x6b, 0x74, 0xd4, 0xa7, 0x7f]);
        let title = VODKA.image_name(&hash);
        assert_eq!(title, "larp-image-b99f876b74d4a77f.dll");
        assert!(VODKA.loads(&title) && VODKA.loads("sdl3.dll"));
        assert!(!VODKA.loads("fps.dll"));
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
