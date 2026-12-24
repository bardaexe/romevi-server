// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! No game runtime is named outside the two places that know them: the descriptions in
//! `crates/romevi-abi/runtimes`, which `runtimes.rs` lists, and the code of their families in
//! `crates/romevi-client/src/selfhost/family`. A comment that says where ported code came from may
//! name its project.

use std::path::{Path, PathBuf};

use romevi_abi::runtimes::{Description, all};

/// The places that may name a runtime, from the repository's root.
const KNOW_THEM: [&str; 5] = [
    "crates/romevi-abi/runtimes/",
    "crates/romevi-abi/src/runtimes.rs",
    "crates/romevi-abi/tests/no_runtime_names.rs",
    "crates/romevi-abi/tests/stand-in.toml",
    "crates/romevi-client/src/selfhost/family/",
];
/// Where every comment is a port's: the key prompts, ported from the runtimes' own.
const PORTED: &str = "crates/romevi-prompts/";
/// What a file says that has ported code in it.
const PORT_NOTICE: &str = "orted from";
/// The families are named in code by these words, and their variables begin so.
const FAMILIES: [&str; 3] = ["larp", "vodka", "bogdy"];
/// The kinds of file read.
const KINDS: [&str; 5] = ["rs", "lua", "toml", "js", "html"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, found);
        } else if path
            .extension()
            .is_some_and(|kind| KINDS.iter().any(|known| kind == *known))
        {
            found.push(path);
        }
    }
}

/// The words that give a runtime away, in lower case.
fn words(runtimes: &[Description]) -> Vec<String> {
    let mut words: Vec<String> = FAMILIES.iter().map(|word| word.to_string()).collect();
    for runtime in runtimes {
        words.extend([
            runtime.name.to_lowercase(),
            runtime.program.to_lowercase(),
            runtime.mark.clone().unwrap_or_default().to_lowercase(),
            runtime.title_prefix.to_lowercase(),
            runtime.title_thread.to_lowercase(),
        ]);
    }
    words.retain(|word| !word.is_empty());
    words
}

/// The lines of a file that name a runtime, with their numbers.
fn named(file: &str, text: &str, words: &[String]) -> Vec<String> {
    let ported = file.starts_with(PORTED) || text.contains(PORT_NOTICE);
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if ported && line.trim_start().starts_with("//") {
            continue;
        }
        let lower = line.to_lowercase();
        if words.iter().any(|word| lower.contains(word)) {
            found.push(format!("{file}:{}: {}", index + 1, line.trim()));
        }
    }
    found
}

#[test]
fn nothing_else_names_a_runtime() {
    let root = root();
    let mut paths = Vec::new();
    files(&root.join("crates"), &mut paths);
    assert!(paths.len() > 100, "the crates were not found");
    let words = words(all());
    let mut found = Vec::new();
    for path in paths {
        let file = path.strip_prefix(&root).unwrap().to_string_lossy();
        let file = file.replace('\\', "/");
        if KNOW_THEM.iter().any(|place| file.starts_with(place)) {
            continue;
        }
        // A file that is not text names nothing.
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        found.extend(named(&file, &text, &words));
    }
    assert!(
        found.is_empty(),
        "a runtime is named outside its description and its family's code:\n{}",
        found.join("\n")
    );
}

#[test]
fn a_name_is_found_and_a_ports_notice_is_not() {
    let words = words(all());
    let ported = format!("// P{PORT_NOTICE} VODKA.\nlet a = \"LARP_X\";\n");
    assert_eq!(
        named("crates/a/src/a.rs", &ported, &words),
        ["crates/a/src/a.rs:2: let a = \"LARP_X\";"]
    );
    assert_eq!(named("a.rs", "// as Vodka does\n", &words).len(), 1);
    assert!(named("a.rs", "// the runtime\n", &words).is_empty());
}
