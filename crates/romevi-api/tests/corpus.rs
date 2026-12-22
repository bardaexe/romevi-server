// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every script of the repository compiles on Pluto without a warning: the API's own files, the
//! example resources, and the code of the guides and the skills, in the default mode and, unless
//! it shows Pluto's own syntax, in compatible mode too.
use romevi_api::examples::compiles;
use std::path::{Path, PathBuf};

/// The first line of code that is Pluto and not Lua.
const PLUTO_ONLY: &str = "-- pluto";
/// Names a resource whose scripts are read in compatible mode.
const COMPATIBLE: &str = "compatible_mode 'on'";

fn files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, found);
        } else {
            found.push(path);
        }
    }
}

fn below(folder: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    files(&romevi_api::root().join(folder), &mut found);
    found.sort();
    found
}

fn is_script(path: &Path) -> bool {
    path.extension()
        .is_some_and(|kind| kind == "lua" || kind == "pluto")
}

fn text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap().replace("\r\n", "\n")
}

#[test]
fn the_api_s_own_code_compiles_in_both_modes_without_a_warning() {
    let mut problems = Vec::new();
    for folder in [
        "crates/romevi-script/src/api",
        "crates/romevi-script/src/ingame",
    ] {
        for path in below(folder).into_iter().filter(|path| is_script(path)) {
            if let Err(why) = compiles(&text(&path), true) {
                problems.push(format!("{}: {why}", path.display()));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_example_resource_compiles_without_a_warning() {
    let mut problems = Vec::new();
    for path in below("examples").into_iter().filter(|path| is_script(path)) {
        let code = text(&path);
        let manifest = ["manifest.pluto", "manifest.lua"]
            .iter()
            .filter_map(|name| std::fs::read_to_string(path.with_file_name(name)).ok())
            .any(|manifest| manifest.contains(COMPATIBLE));
        // The example of compatible mode uses a keyword as a name: only its own mode takes it.
        if manifest || code.contains(COMPATIBLE) {
            continue;
        }
        // The guide's example of Pluto's syntax compiles in the default mode only.
        let result = compiles(&code, true).or_else(|why| match compiles(&code, false) {
            Ok(()) if shows_pluto(&code) => Ok(()),
            _ => Err(why),
        });
        if let Err(why) = result {
            problems.push(format!("{}: {why}", path.display()));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Whether a line of `code` starts a statement compatible mode does not have.
fn shows_pluto(code: &str) -> bool {
    ["class ", "local class ", "switch ", "enum "]
        .iter()
        .any(|word| code.lines().any(|line| line.trim_start().starts_with(word)))
}

#[test]
fn the_code_of_the_guides_and_the_skills_compiles_without_a_warning() {
    let mut problems = Vec::new();
    for path in ["docs/site", "tools/skills"].into_iter().flat_map(below) {
        if path.extension().is_none_or(|kind| kind != "md") {
            continue;
        }
        let page = text(&path);
        let mut lines = page.lines().enumerate();
        while let Some((number, line)) = lines.next() {
            let info = line.trim_start().strip_prefix("```").unwrap_or_default();
            let mut words = info.split_whitespace();
            // `before` marks code of another platform (the porting guide) and what no longer
            // works (the migration page).
            if words.next() != Some("lua") || words.any(|word| word == "before") {
                continue;
            }
            let code: Vec<&str> = lines
                .by_ref()
                .map(|(_, line)| line)
                .take_while(|line| line.trim() != "```")
                .collect();
            let pluto = code.first().is_some_and(|line| line.trim() == PLUTO_ONLY);
            if let Err(why) = compiles(&code.join("\n"), !pluto) {
                problems.push(format!("{}:{}: {why}", path.display(), number + 1));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
