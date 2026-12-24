// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! The game runtimes ROME VI may be loaded into as a mod. Each has one description, a file in
//! `runtimes/`, and nothing else in ROME VI names a runtime but the code of its family
//! (`romevi-client/src/selfhost/family`): `tests/no_runtime_names.rs` holds that. The mod's first
//! DLL and the framework read the same descriptions.
//!
//! A runtime is known by the text its program carries, never by its file name: forks of one another
//! share theirs. A fork nobody described is taken by the description without a mark. A release that is not
//! listed runs with its runtime's newest row. Whatever the row says, a switch counts only when the
//! program itself names it ([`names`]): a runtime that does not know a switch is never given it.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

/// The descriptions built in. The first is of the runtime ROME VI's own game client is made from.
/// One without a mark comes last: it stands for the rest of its family.
const DESCRIPTIONS: [&str; 5] = [
    include_str!("../runtimes/vodka.toml"),
    include_str!("../runtimes/bogdy.toml"),
    include_str!("../runtimes/larp-more-better.toml"),
    include_str!("../runtimes/larpcity.toml"),
    include_str!("../runtimes/larp.toml"),
];

/// ROME VI's own game client carries this, and attaches the framework itself.
const OWN_MARK: &[u8] = b"romevi_attach_host_v1";
/// The longest build mark read.
const BUILD_MAX: usize = 64;
/// How many hex digits of the executable's BLAKE3 the title's mapped copy is named with.
const TITLE_DIGITS: usize = 16;

/// One runtime.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Description {
    pub id: String,
    /// What it is called, for the log, the player and the server.
    pub name: String,
    pub site: String,
    /// The family whose code drives it.
    pub family: String,
    /// Its program's file name.
    pub program: String,
    /// A text only its program carries. None: any program that maps the title under
    /// [`Description::title_prefix`] and has no other's mark.
    #[serde(default)]
    pub mark: Option<String>,
    /// The program's build and `;` follow the mark. Else the build is not said, and a release is known
    /// by the program carrying the release's [`Release::build`] anywhere.
    #[serde(default = "yes")]
    pub marks_build: bool,
    /// The word on the program's command line that the game executable follows.
    pub run: String,
    /// How the name of the title's mapped copy begins, before the first digits of the executable's
    /// BLAKE3 and `.dll`; in lower case.
    pub title_prefix: String,
    /// The thread it starts the title on.
    pub title_thread: String,
    /// The key of its own menu, as Windows numbers keys.
    pub menu_key: u32,
    /// The modules it loads itself, by name in lower case, then by how the name begins.
    pub modules: Vec<String>,
    pub module_starts: Vec<String>,
    pub mods: Mods,
    pub folders: Folders,
    pub settings: Settings,
    pub paper_white: PaperWhite,
    pub log: Log,
    /// Oldest first. Each was read before it was written down.
    #[serde(rename = "release")]
    pub releases: Vec<Release>,
}

/// Where it loads mods from.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Mods {
    /// Its own folder, beside its program.
    pub folder: String,
    /// The same folder one level above its program's is read too, before that.
    #[serde(default)]
    pub above: bool,
    /// The same folder in [`Folders::user`] is read too, last.
    #[serde(default)]
    pub user: bool,
    /// The variable that names another folder, read first.
    #[serde(default)]
    pub variable: Option<String>,
    /// The variable that turns mods off.
    pub off: String,
}

/// The variables that name the folders it writes to.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Folders {
    /// The player's saves and settings.
    pub data: String,
    /// Shaders and pipelines.
    pub cache: String,
    /// Its folder in the user's local application data, for when no variable names one.
    pub user: String,
    /// The data folder's name, in that folder or beside the program.
    pub data_name: String,
    /// A data folder beside the program is used when it is there.
    pub portable: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Its settings file, in the data folder.
    pub file: Vec<String>,
    /// The variables that name the player's keys file, and the look of the key prompts.
    pub bindings: String,
    pub prompts: String,
    /// ROME VI's own key pictures know which keys it gives a control in a vehicle (`romevi-prompts`,
    /// `rules::stock`). Else the runtime's own pictures stay: only they are right there.
    #[serde(default)]
    pub keys_known: bool,
}

/// Where the brightness of white in HDR is said, in nits.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PaperWhite {
    pub variable: String,
    /// The key in the settings file.
    pub key: String,
    /// When neither says one.
    pub default: u16,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Log {
    /// The variable that names the file its log also goes to.
    pub file: String,
    /// Which part of it writes the frame rate's line.
    pub frame_rate: String,
}

/// One release of a runtime: what it can do.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub version: String,
    /// What the program's build mark says, up to its first `-`.
    pub build: String,
    /// It goes on without a mod that does not load.
    pub goes_on_without_a_mod: bool,
    pub switches: Switches,
}

/// The environment switches of a release: read by it once, after its mods are loaded.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Switches {
    /// Loads mods only from the folder [`Mods::variable`] names, not from its own.
    pub only_mods_folder: Option<String>,
    /// The store ids of the add-ons the player owns.
    pub owned: Option<String>,
    pub weather_fix: Option<String>,
    pub rain_fix: Option<String>,
    /// Steadier sound: each switch with its value.
    pub steadier_sound: BTreeMap<String, String>,
    /// Takes away the Discord presence the runtime itself shows; none when it shows none.
    pub presence_off: Option<Setting>,
}

/// A switch and the value that sets it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub name: String,
    pub value: String,
}

fn yes() -> bool {
    true
}

impl Description {
    /// Read a description.
    pub fn read(text: &str) -> Result<Description, String> {
        let read: Description = toml::from_str(text).map_err(|error| error.to_string())?;
        if read.releases.is_empty() {
            return Err(format!("{} has no release", read.id));
        }
        Ok(read)
    }

    /// The name of the title's mapped copy, for the game executable with this BLAKE3.
    pub fn title_name(&self, blake3: &[u8; 32]) -> String {
        let digits: String = blake3.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("{}{}.dll", self.title_prefix, &digits[..TITLE_DIGITS])
    }

    /// Whether a module of this name, in lower case, is one it loads itself.
    pub fn loads(&self, module: &str) -> bool {
        self.modules.iter().any(|own| own == module)
            || self.module_starts.iter().any(|s| module.starts_with(s))
    }
}

/// Every runtime described.
pub fn all() -> &'static [Description] {
    static ALL: LazyLock<Vec<Description>> = LazyLock::new(|| {
        // A description that cannot be read fails this crate's tests, never a player.
        let read = |text: &&str| Description::read(text).ok();
        DESCRIPTIONS.iter().filter_map(read).collect()
    });
    &ALL
}

/// What ROME VI's own game client is like.
pub fn own_client() -> &'static Description {
    &all()[0]
}

/// The runtime a program is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    pub description: &'static Description,
    pub release: &'static Release,
    /// The program's build mark, whole; empty when it says none.
    pub build: String,
    /// This very release is described; else the row is the newest.
    pub known: bool,
}

impl Runtime {
    /// Its name and version, for the log and the server.
    pub fn name(&self) -> String {
        format!("{} {}", self.description.name, self.release.version)
            .trim_end()
            .to_owned()
    }
}

/// Why ROME VI stays idle in a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// ROME VI's own game client, which attaches the framework itself.
    Own,
    /// It maps the title as a runtime here does, but is not described.
    NotVerified,
    /// Not of a kind ROME VI knows.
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
    identify_among(all(), program)
}

/// [`identify`], among these descriptions.
pub fn identify_among(
    runtimes: &'static [Description],
    program: &[u8],
) -> Result<Runtime, Refused> {
    if find(program, OWN_MARK).is_some() {
        return Err(Refused::Own);
    }
    let marked = runtimes.iter().find_map(|runtime| {
        let mark = runtime.mark.as_ref()?;
        Some((runtime, find(program, mark.as_bytes())? + mark.len()))
    });
    let unmarked = || {
        let of_the_family = |runtime: &&Description| {
            runtime.mark.is_none() && names(program, &runtime.title_prefix)
        };
        Some((runtimes.iter().find(of_the_family)?, 0))
    };
    let Some((description, build_at)) = marked.or_else(unmarked) else {
        let alike = runtimes
            .iter()
            .any(|runtime| names(program, &runtime.title_prefix));
        return Err(if alike {
            Refused::NotVerified
        } else {
            Refused::Unknown
        });
    };
    let carried = |release: &&Release| !release.build.is_empty() && names(program, &release.build);
    let (build, exact) = if description.marks_build {
        let build: String = program[build_at..]
            .iter()
            .take(BUILD_MAX)
            .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'-')
            .map(|&byte| char::from(byte))
            .collect();
        let commit = build.split('-').next().unwrap_or_default();
        let exact = description.releases.iter().find(|r| r.build == commit);
        (build, exact)
    } else {
        let exact = description.releases.iter().rev().find(carried);
        (exact.map(|r| r.build.clone()).unwrap_or_default(), exact)
    };
    let release = exact
        .or(description.releases.last())
        .ok_or(Refused::NotVerified)?;
    Ok(Runtime {
        description,
        release,
        known: exact.is_some(),
        build,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A runtime that is none: other names for everything, so nothing can lean on one runtime's.
    const STAND_IN: &str = include_str!("../tests/stand-in.toml");

    fn program(parts: &[&str]) -> Vec<u8> {
        let mut bytes = b"MZ....V.".to_vec();
        for part in parts {
            bytes.extend(part.as_bytes());
            bytes.push(0);
        }
        bytes
    }

    /// A program of `runtime`, as built from `build`.
    fn marked(runtime: &Description, build: &str) -> Vec<u8> {
        let prefix = &runtime.title_prefix;
        match &runtime.mark {
            Some(mark) if runtime.marks_build => program(&[prefix, &format!("{mark}{build};")]),
            Some(mark) => program(&[prefix, mark, build]),
            None => program(&[prefix]),
        }
    }

    #[test]
    fn every_description_is_read_and_its_releases_go_from_old_to_new() {
        assert_eq!(all().len(), DESCRIPTIONS.len());
        for runtime in all() {
            for pair in runtime.releases.windows(2) {
                assert_ne!(pair[0].build, pair[1].build);
                assert!(pair[0].version < pair[1].version);
            }
        }
    }

    #[test]
    fn a_described_release_is_known_and_a_newer_one_takes_the_newest_row() {
        for runtime in all() {
            let oldest = &runtime.releases[0];
            let build = match runtime.marks_build {
                true => format!("{}-20261214171456", oldest.build),
                false => oldest.build.clone(),
            };
            let old = identify(&marked(runtime, &build)).unwrap();
            assert_eq!(old.description, runtime, "{}", runtime.id);
            assert_eq!(old.known, runtime.mark.is_some());
            assert_eq!((old.release, old.build), (oldest, build));
            let newer = identify(&marked(runtime, "0123456789ab-20270101000000")).unwrap();
            assert!(!newer.known);
            assert_eq!(Some(newer.release), runtime.releases.last());
        }
    }

    #[test]
    fn our_own_client_and_what_was_never_read_are_left_alone() {
        let first = own_client();
        let own = [marked(first, "dev"), program(&["romevi_attach_host_v1"])].concat();
        assert_eq!(identify(&own), Err(Refused::Own));
        assert_eq!(identify(&program(&["a game"])), Err(Refused::Unknown));
        assert_eq!(identify(&[]), Err(Refused::Unknown));
    }

    #[test]
    fn another_runtime_is_only_another_description() {
        let stand_in = Description::read(STAND_IN).unwrap();
        let both: &'static [Description] = vec![own_client().clone(), stand_in].leak();
        let found = identify_among(both, &marked(&both[1], "aa11")).unwrap();
        assert!(found.known);
        assert_eq!(found.name(), "Stand-in 1.0");
        assert_eq!(
            found.description.title_name(&[0xab; 32]),
            "title-abababababababab.dll"
        );
        assert!(found.description.loads("standin-audio.dll"));
        assert!(!found.description.loads("sdl3.dll"));
        assert_eq!(found.release.switches, Switches::default());
        // The first is still found by its own mark.
        let first = identify_among(both, &marked(&both[0], "x")).unwrap();
        assert_eq!(first.description, &both[0]);
    }

    #[test]
    fn forks_with_the_same_names_are_told_apart_by_their_marks() {
        let names: std::collections::BTreeSet<_> = all().iter().map(|r| &r.name).collect();
        assert_eq!(names.len(), all().len(), "the player reads the name");
        for runtime in all().iter().filter(|runtime| runtime.mark.is_some()) {
            let mark = runtime.mark.as_ref().unwrap();
            for other in all().iter().filter(|other| other.id != runtime.id) {
                assert!(!other.mark.as_ref().is_some_and(|text| text.contains(mark)));
            }
        }
    }

    #[test]
    fn a_fork_nobody_described_is_taken_by_the_one_without_a_mark() {
        let last = all().last().unwrap();
        assert!(last.mark.is_none());
        assert_eq!(all().iter().filter(|r| r.mark.is_none()).count(), 1);
        let fork = identify(&program(&["a fork", &last.title_prefix])).unwrap();
        assert_eq!((fork.description, fork.known), (last, false));
        // One that maps the title under a name of its own is not.
        let marked = all().iter().find(|r| r.title_prefix != last.title_prefix);
        let alike = program(&[&marked.unwrap().title_prefix]);
        assert_eq!(identify(&alike), Err(Refused::NotVerified));
    }

    #[test]
    fn a_description_with_an_unknown_key_or_no_release_is_refused() {
        assert!(Description::read(&format!("unknown = 1\n{STAND_IN}")).is_err());
        let none = STAND_IN.split("[[release]]").next().unwrap();
        assert!(Description::read(none).is_err());
        assert!(Description::read(&format!("release = []\n{none}")).is_err());
    }

    #[test]
    fn a_switch_counts_only_when_the_program_names_it() {
        let bytes = program(&["RUNTIME_RAIN_FI", "RUN_RUNTIME_OWNED"]);
        assert!(!names(&bytes, "RUNTIME_RAIN_FIX"));
        assert!(names(&bytes, "RUNTIME_OWNED"));
    }
}
