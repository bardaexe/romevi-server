// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What else is in this game, when the framework runs in another runtime as a mod: other mods and
//! loaders beside the program, VISE, and the modules loaded that are neither Windows', the
//! runtime's nor ROME VI's. The player plays online with ROME VI as the only mod, so a finding
//! keeps the game from joining ([`Report::refusal`]); the launcher and the server hear it. It
//! informs the player; a server never relies on it (`docs/framework/SECURITY.md`).
//!
//! What VISE leaves beside the program was read from a runtime's own launcher (its "Mods" page finds
//! and manages VISE): its proxy `xinput1_4.dll` (`.off` or `.disabled` when turned off),
//! `vise_core.dll`, `vise.ini`, its manifests, and its plugin `vise-luau.asi`. VISE is active
//! whatever the runtime's mods switches say.
//!
//! VIper is a small file that loads its core as the game starts, unless its own switch
//! [`VIPER_SWITCH`] is set. A start into a server sets it. The file may then stay where it is; the
//! switch counts for nothing while the core is in the game.

use std::collections::BTreeSet;
use std::sync::Mutex;

/// What the check looks at.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// The files beside the program, by name.
    pub beside: Vec<String>,
    /// The files in its `plugins` and `scripts` folders (`folder\name`).
    pub inside: Vec<String>,
    /// The files in the folders the runtime loads mods from, by name.
    pub mods: Vec<String>,
    /// VIper's own files among those beside the program and in the mods folders
    /// ([`is_vipers`]). They are not in the lists above.
    pub viper: Vec<String>,
    /// This game has VIper's switch ([`VIPER_SWITCH`]).
    pub viper_off: bool,
    /// Every loaded module's full path.
    pub modules: Vec<String>,
    pub runtime_dir: String,
    pub framework_dir: String,
    pub windows_dir: String,
    /// The libraries ROME VI itself loaded, each by its full path: the server's mods, which the
    /// player allowed (`crate::mods`).
    pub ours: Vec<String>,
    /// Under Wine or Proton DXVK's and vkd3d-proton's DLLs beside the program are the runtime's
    /// documented setup.
    pub wine: bool,
}

/// What it found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Another mod or a loader: a proxy DLL, a file in a mods folder, ViceHook or an ASI plugin.
    pub loaders: Vec<String>,
    /// Those of `loaders` that are VIper's: a start with its switch has none of them.
    pub viper: Vec<String>,
    /// VISE's files.
    pub vise: Vec<String>,
    /// Loaded modules that are not Windows', the runtime's or ROME VI's (file names).
    pub modules: Vec<String>,
}

/// ROME VI's own file in a mods folder.
const OWN_MOD: &str = "romevi.dll";
const VICEHOOK: &str = "vicehook.dll";
/// The DLL names Windows loads from the program's folder before its own: the names loaders take.
const PROXIES: [&str; 22] = [
    "version.dll",
    "dinput8.dll",
    "dinput.dll",
    "dsound.dll",
    "winhttp.dll",
    "wininet.dll",
    "d3d9.dll",
    "d3d10.dll",
    "d3d11.dll",
    "dxgi.dll",
    "d3d12.dll",
    "d3d12core.dll",
    "xinput1_3.dll",
    "xinput1_4.dll",
    "xinput9_1_0.dll",
    "winmm.dll",
    "hid.dll",
    "setupapi.dll",
    "msimg32.dll",
    "dbghelp.dll",
    "iphlpapi.dll",
    "bcryptprimitives.dll",
];
/// The proxies that are DXVK and vkd3d-proton under Wine.
const WINE_GRAPHICS: [&str; 3] = ["dxgi.dll", "d3d12.dll", "d3d12core.dll"];
const VISE_FILES: [&str; 7] = [
    "xinput1_4.dll",
    "vise_core.dll",
    "vise.ini",
    ".vise-install-manifest.json",
    ".vise-manage-manifest.json",
    ".vise-stage-manifest.json",
    "vise-luau.asi",
];
/// Where Vice Mods puts a mod's files, in the game's folder. Its loader loads them itself, from no mods
/// folder of the runtime.
const VICE_MODS: &str = r"\vicemods\plugins\";
/// VIper's own switch. Its loader files read it before anything else, and with any text in it they
/// load nothing (`loader/asi/src/start.rs` of github.com/viper-community/viper).
pub const VIPER_SWITCH: &str = "VIPER_OFF";
/// The names VIper's loader file has: in a mods folder, and as a proxy beside the program.
const VIPER_FILES: [&str; 3] = ["viper_asi.dll", "xinput1_4.dll", "version.dll"];
/// What each of them asks VIper's core for by name, so the text is in the file.
const VIPER_START: &[u8] = b"viper_core_start\0";
/// The largest file looked into for it, in bytes: VIper's have 6 to 9 KB.
pub const VIPER_FILE_MAX: u64 = 64 * 1024;
/// How the name of VIper's core begins: it runs from a copy named after the game's process.
const VIPER_CORE: &str = "viper_core";
/// Steam's and OBS's overlays: by name, and by how the name begins.
const OVERLAY: &str = "gameoverlayrenderer64.dll";
const OVERLAY_START: &str = "graphics-hook";

fn is_library(name: &str) -> bool {
    name.ends_with(".dll") || name.ends_with(".asi")
}

/// Turned off, as the runtimes' launchers do it.
fn turned_off(name: &str) -> bool {
    name.ends_with(".off") || name.ends_with(".disabled")
}

/// Whether a file of this name can be VIper's: only then its content is looked at.
pub fn may_be_vipers(name: &str) -> bool {
    VIPER_FILES
        .iter()
        .any(|file| file.eq_ignore_ascii_case(name))
}

/// Whether the file `name` with this content is the one VIper is loaded by, and not another mod or
/// VISE under the same name.
pub fn is_vipers(name: &str, content: &[u8]) -> bool {
    may_be_vipers(name)
        && content.len() as u64 <= VIPER_FILE_MAX
        && content
            .windows(VIPER_START.len())
            .any(|part| part == VIPER_START)
}

/// A path's file name, in small letters.
fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
        .to_lowercase()
}

fn under(path: &str, folder: &str) -> bool {
    let folder = folder.trim_end_matches(['\\', '/']);
    let (path, folder) = (path.to_lowercase(), folder.to_lowercase());
    !folder.is_empty()
        && path
            .strip_prefix(&folder)
            .is_some_and(|rest| rest.starts_with(['\\', '/']))
}

/// The mod of Vice Mods a loaded module is, by its path from the game's folder on.
fn of_vice_mods(path: &str) -> Option<String> {
    let path = path.to_lowercase().replace('/', r"\");
    let at = path.find(VICE_MODS)?;
    Some(path[at + 1..].to_owned())
}

fn beside(inputs: &Inputs, report: &mut Report) {
    for file in &inputs.beside {
        let name = file.to_lowercase();
        if VISE_FILES.contains(&name.as_str())
            || (name.starts_with("vise") && name.ends_with(".asi"))
        {
            report.vise.push(file.clone());
            continue;
        }
        let wines = inputs.wine && WINE_GRAPHICS.contains(&name.as_str());
        if (PROXIES.contains(&name.as_str()) && !wines)
            || name == VICEHOOK
            || name.ends_with(".asi")
        {
            report.loaders.push(file.clone());
        }
    }
}

fn inside(inputs: &Inputs, report: &mut Report) {
    for file in &inputs.inside {
        let name = file.to_lowercase();
        let script = name.ends_with(".lua") || name.ends_with(".luau");
        if name.starts_with("plugins") && is_library(&name) {
            report.loaders.push(file.clone());
        } else if name.starts_with("scripts") && (script || is_library(&name)) {
            report.vise.push(file.clone());
        }
    }
    for file in &inputs.mods {
        let name = file.to_lowercase();
        if is_library(&name) && name != OWN_MOD {
            report.loaders.push(file.clone());
        }
    }
}

/// VIper: nothing when it is switched off and its core is not there. A core that runs counts, switch
/// or not.
fn viper(inputs: &Inputs, report: &mut Report) {
    let ours = |path: &String| inputs.ours.iter().any(|own| own.eq_ignore_ascii_case(path));
    let cores: Vec<String> = (inputs.modules.iter())
        .filter(|path| !ours(path))
        .map(|path| file_name(path))
        .filter(|name| name.starts_with(VIPER_CORE) && is_library(name))
        .collect();
    if inputs.viper_off && cores.is_empty() {
        return;
    }
    for name in inputs.viper.iter().chain(&cores) {
        // One the runtime loads from its mods folder is told already, and no switch leaves it out.
        let told = |found: &String| found.eq_ignore_ascii_case(name);
        if !report.loaders.iter().any(told) {
            report.loaders.push(name.clone());
            report.viper.push(name.clone());
        }
    }
}

fn loaded(inputs: &Inputs, report: &mut Report) {
    let mut seen = BTreeSet::new();
    for path in &inputs.modules {
        let name = file_name(path);
        if name == OWN_MOD
            || inputs.ours.iter().any(|own| own.eq_ignore_ascii_case(path))
            || name.ends_with(".exe")
            || under(path, &inputs.windows_dir)
            || under(path, &inputs.framework_dir)
            || super::host::runtime().loads(&name)
            || name == OVERLAY
            || name.starts_with(OVERLAY_START)
        {
            continue;
        }
        if let Some(mod_of_theirs) = of_vice_mods(path) {
            report.loaders.push(mod_of_theirs);
        }
        let of_runtime = under(path, &inputs.runtime_dir);
        if inputs.wine && of_runtime && WINE_GRAPHICS.contains(&name.as_str()) {
            continue;
        }
        // One that runs counts even when its file was hidden away.
        let runs = name == VICEHOOK || name.ends_with(".asi") || name.starts_with("vise");
        let told = |found: &String| found.to_lowercase() == name;
        if runs && !report.loaders.iter().chain(&report.vise).any(told) {
            report.loaders.push(name.clone());
        }
        if seen.insert(name.clone()) {
            report.modules.push(name);
        }
    }
}

/// Look at what is there. What is turned off (`.off`, `.disabled`) does not count: its name ends
/// in no library's.
pub fn check(mut inputs: Inputs) -> Report {
    for files in [&mut inputs.beside, &mut inputs.inside, &mut inputs.mods] {
        files.retain(|file| !turned_off(&file.to_lowercase()));
    }
    let mut report = Report::default();
    beside(&inputs, &mut report);
    inside(&inputs, &mut report);
    viper(&inputs, &mut report);
    loaded(&inputs, &mut report);
    report
}

impl Report {
    /// ROME VI is the only mod.
    pub fn clean(&self) -> bool {
        self.loaders.is_empty() && self.vise.is_empty()
    }

    /// Short findings for the launcher and the server: `loader:...`, then `vise:...`.
    pub fn findings(&self) -> Vec<String> {
        let loaders = self.loaders.iter().map(|name| format!("loader:{name}"));
        loaders
            .chain(self.vise.iter().map(|name| format!("vise:{name}")))
            .collect()
    }

    /// Why the game does not join a server, in words for the player; none when it may.
    pub fn refusal(&self) -> Option<String> {
        /// How many names the player is told.
        const NAMED: usize = 5;
        if self.clean() {
            return None;
        }
        let all: Vec<&str> = self
            .loaders
            .iter()
            .chain(&self.vise)
            .map(String::as_str)
            .collect();
        let more = all.len().saturating_sub(NAMED);
        let mut names = all[..all.len().min(NAMED)].join(", ");
        if more > 0 {
            names.push_str(&format!(" and {more} more"));
        }
        let viper = if self.viper.is_empty() {
            ""
        } else {
            " VIper is one of them: switch it off for this game runtime in VIper Mod Manager, under \
             Your runtimes."
        };
        Some(format!(
            "Online, ROME VI has to be the only mod in the game. Turn these off, then start the \
             game again: {names}.{viper}"
        ))
    }
}

static REPORT: Mutex<Option<Report>> = Mutex::new(None);

/// What was found last; none in ROME VI's own game client.
pub fn report() -> Option<Report> {
    REPORT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Keep what was found now. Whether other mods and loaders are not those found before.
pub fn found(report: Report) -> bool {
    let mut kept = REPORT.lock().unwrap_or_else(|e| e.into_inner());
    let known = kept.as_ref().map(Report::findings);
    let changed = known != Some(report.findings());
    *kept = Some(report);
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// The modules of [`stock`], but for the title.
    const MODULES: &[&str] = &[
        r"C:\Runtime\runtime.exe",
        r"C:\Runtime\mods\romevi.dll",
        r"C:\Runtime\streamline\sl.interposer.dll",
        r"C:\Runtime\D3D12\D3D12Core.dll",
        r"C:\Runtime\mfg\MFGUnlocker.dll",
        r"C:\Windows\System32\winmm.dll",
        r"C:\Users\p\AppData\Local\ROME VI\mod\versions\1.0\framework\romevi-client.dll",
        r"C:\Program Files (x86)\Steam\gameoverlayrenderer64.dll",
    ];

    /// A stock runtime with ROME VI as its only mod.
    fn stock() -> Inputs {
        let title = super::super::host::runtime().title_name(&[0xb9; 32]);
        let mut modules = names(MODULES);
        modules.push(format!(r"C:\Users\p\AppData\Local\images\{title}"));
        Inputs {
            beside: names(&["runtime.exe", "SDL3.dll", "README.md", "launcher.exe"]),
            inside: names(&[r"scripts\get-runtimes.ps1"]),
            mods: names(&["romevi.dll", "readme.txt"]),
            viper: Vec::new(),
            viper_off: false,
            modules,
            runtime_dir: r"C:\Runtime".into(),
            framework_dir: r"C:\Users\p\AppData\Local\ROME VI\mod\versions\1.0\framework\".into(),
            windows_dir: r"C:\WINDOWS".into(),
            ours: Vec::new(),
            wine: false,
        }
    }

    #[test]
    fn a_stock_runtime_with_rome_vi_alone_is_clean() {
        let report = check(stock());
        assert_eq!(report, Report::default());
        assert!(report.clean() && report.refusal().is_none());
    }

    #[test]
    fn a_servers_mod_counts_only_by_the_very_path_rome_vi_loaded() {
        let own = r"C:\Users\p\AppData\Local\ROME VI\server-mods\running\7\0-ab\menu.asi";
        let mut inputs = stock();
        inputs.ours = names(&[own]);
        inputs.modules.push(own.to_uppercase());
        assert!(check(inputs).clean());
        let mut inputs = stock();
        inputs.ours = names(&[own]);
        inputs.modules.push(r"C:\Games\menu.asi".into());
        assert!(!check(inputs).clean());
    }

    #[test]
    fn a_mod_loaded_by_vice_mods_is_named_and_rome_vi_from_there_is_not() {
        let mut inputs = stock();
        inputs.framework_dir = r"D:\GTA\vicemods\plugins\us\rome-vi\romevi\1.0\framework".into();
        inputs.modules.extend(names(&[
            r"D:\GTA\vicemods\plugins\us\rome-vi\romevi.dll",
            r"D:\GTA\vicemods\plugins\us\rome-vi\romevi\1.0\framework\romevi-client.dll",
        ]));
        assert!(check(inputs.clone()).clean());
        let trainer = r"D:\GTA\ViceMods\plugins\them\menu\Menu.dll";
        inputs.modules.push(trainer.into());
        assert_eq!(
            check(inputs).loaders,
            [r"vicemods\plugins\them\menu\menu.dll"]
        );
    }

    #[test]
    fn other_mods_proxies_and_vicehook_keep_the_game_from_joining() {
        let mut inputs = stock();
        inputs.beside.extend(names(&["version.dll", "trainer.asi"]));
        inputs.mods.extend(names(&["Fps.dll", "old.asi.off"]));
        inputs.modules.extend(names(&[
            r"C:\Runtime\mods\Fps.dll",
            r"D:\elsewhere\hidden.asi",
            r"D:\elsewhere\recorder.dll",
        ]));
        let report = check(inputs);
        assert_eq!(
            report.loaders,
            ["version.dll", "trainer.asi", "Fps.dll", "hidden.asi"]
        );
        assert_eq!(report.modules, ["fps.dll", "hidden.asi", "recorder.dll"]);
        let words = report.refusal().unwrap();
        assert!(
            words.contains("Fps.dll") && words.contains("only mod"),
            "{words}"
        );
        assert_eq!(report.findings()[0], "loader:version.dll");
    }

    /// VIper installed: its file in the mods folder, loaded by the runtime. `core`: it runs.
    fn with_viper(off: bool, core: bool) -> Inputs {
        let mut inputs = stock();
        inputs.viper = names(&["viper_asi.dll"]);
        inputs.viper_off = off;
        inputs.modules.push(r"C:\Runtime\mods\viper_asi.dll".into());
        if core {
            let core = r"C:\Users\p\AppData\Local\VIper\core\run\viper_core-4711.dll";
            inputs.modules.push(core.into());
        }
        inputs
    }

    #[test]
    fn viper_may_stay_only_when_it_is_switched_off_and_its_core_is_not_there() {
        let off = check(with_viper(true, false));
        assert!(off.clean() && off.refusal().is_none());
        assert_eq!(off.modules, ["viper_asi.dll"]);
        // Its switch alone, set by hand while its core runs, is not enough.
        let set_by_hand = check(with_viper(true, true));
        let on = check(with_viper(false, true));
        for report in [&set_by_hand, &on] {
            assert_eq!(report.loaders, ["viper_asi.dll", "viper_core-4711.dll"]);
            assert_eq!(report.viper, report.loaders);
        }
        let words = on.refusal().unwrap();
        assert!(words.contains("VIper Mod Manager") && words.contains("viper_asi.dll"));
        // Not switched off, its core not there yet, or its file hidden away.
        assert_eq!(check(with_viper(false, false)).viper, ["viper_asi.dll"]);
        let mut hidden = with_viper(true, true);
        hidden.viper.clear();
        assert_eq!(check(hidden).viper, ["viper_core-4711.dll"]);
    }

    #[test]
    fn vipers_switch_lets_no_other_mod_pass() {
        let mut inputs = with_viper(true, false);
        inputs.beside.push("version.dll".into());
        // The runtime itself loads a core that lies in its mods folder.
        inputs.mods.push("viper_core.dll".into());
        inputs
            .modules
            .push(r"C:\Runtime\mods\viper_core.dll".into());
        let report = check(inputs);
        assert_eq!(
            report.loaders,
            ["version.dll", "viper_core.dll", "viper_asi.dll"]
        );
        assert_eq!(report.viper, ["viper_asi.dll"]);
        let mut others = stock();
        others.viper_off = true;
        others.mods.push("Fps.dll".into());
        let words = check(others).refusal().unwrap();
        assert!(!words.contains("VIper"), "{words}");
    }

    #[test]
    fn a_file_is_vipers_by_its_content_and_not_by_its_name() {
        let theirs = b"MZ..viper_core_start\0..";
        for name in ["viper_asi.dll", "XInput1_4.dll", "version.dll"] {
            assert!(is_vipers(name, theirs), "{name}");
            assert!(!is_vipers(name, b"MZ another loader"), "{name}");
        }
        assert!(!is_vipers("menu.dll", theirs));
        let mut large = theirs.to_vec();
        large.resize(VIPER_FILE_MAX as usize + 1, 0);
        assert!(!is_vipers("viper_asi.dll", &large));
    }

    #[test]
    fn a_module_nobody_knows_is_told_but_does_not_keep_the_game_from_joining() {
        let mut inputs = stock();
        inputs.modules.push(r"D:\tools\recorder.dll".into());
        let report = check(inputs);
        assert_eq!(report.modules, ["recorder.dll"]);
        assert!(report.clean());
    }

    #[test]
    fn vise_is_found_unless_it_is_turned_off() {
        let mut inputs = stock();
        inputs
            .beside
            .extend(names(&["xinput1_4.dll", "vise_core.dll", "vise.ini"]));
        inputs.inside.push(r"scripts\hello.luau".into());
        inputs.modules.push(r"C:\Runtime\vise_core.dll".into());
        let report = check(inputs);
        assert_eq!(
            report.vise,
            [
                "xinput1_4.dll",
                "vise_core.dll",
                "vise.ini",
                r"scripts\hello.luau"
            ]
        );
        assert!(report.loaders.is_empty() && !report.clean());
        let mut off = stock();
        off.beside
            .extend(names(&["xinput1_4.dll.off", "vise_core.dll.disabled"]));
        assert!(check(off).clean());
    }

    #[test]
    fn the_graphics_layers_of_wine_count_only_on_windows() {
        let mut inputs = stock();
        inputs.beside.extend(names(&["dxgi.dll", "d3d12.dll"]));
        inputs.modules.push(r"C:\Runtime\dxgi.dll".into());
        inputs.wine = true;
        assert_eq!(check(inputs.clone()), Report::default());
        inputs.wine = false;
        assert_eq!(check(inputs).loaders, ["dxgi.dll", "d3d12.dll"]);
    }

    #[test]
    fn a_long_list_is_cut_for_the_player() {
        let report = Report {
            loaders: (0..8).map(|number| format!("m{number}.dll")).collect(),
            ..Report::default()
        };
        assert!(report.refusal().unwrap().ends_with("m4.dll and 3 more."));
        assert!(under(r"C:\Windows\a.dll", r"C:\WINDOWS\"));
        assert!(!under(r"C:\WindowsApps\a.dll", r"C:\Windows"));
    }
}
