// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every native the framework names with `native!` is in the table, and the handle a call site
//! keeps is the very entry a search by name gives. Read from the crate's source, so no game is
//! needed.

use std::path::{Path, PathBuf};

use super::named::{NamedNative, NativeName, same};

/// The macro's call as the source writes it (built here, so this file does not name one).
const MACRO: &str = concat!("native", "!(");

/// The ported GPL files, which may not be edited: their calls name natives as plain text and
/// are searched by name on every call.
const PORTED: [&str; 2] = ["gameui/mod.rs", "prompts/"];

/// The `Game` methods and `run`, whose first argument names the native.
const CALLS: [&str; 9] = [
    ".call(",
    ".run(",
    ".bool(",
    ".int(",
    ".float(",
    ".vector(",
    ".entity(",
    ".raw(",
    "run(image,",
];

fn source_files(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            source_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// Each source file of the crate, by its path under `src/` (with `/`), with its comment lines
/// blanked.
fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    source_files(&root, &mut files);
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let relative = path.strip_prefix(&root).unwrap().to_string_lossy();
            let text = std::fs::read_to_string(&path).unwrap();
            let code: Vec<&str> = text
                .lines()
                .map(|line| {
                    if line.trim_start().starts_with("//") {
                        ""
                    } else {
                        line
                    }
                })
                .collect();
            (relative.replace('\\', "/"), code.join("\n"))
        })
        .collect()
}

/// The value of `const <name>: &str = "<value>";` in `code`.
fn constant<'a>(code: &'a str, name: &str) -> Option<&'a str> {
    let start = code.find(&format!("const {name}: &str = \""))?;
    let value = &code[start..];
    let value = &value[value.find('"')? + 1..];
    Some(&value[..value.find('"')?])
}

/// The raw path's call (`Game::raw`), which reads no refusal: the only one a `framework-only`
/// native may be named in.
const RAW_CALL: &str = ".raw(";

/// Every name given to the macro: the file, the name (a literal's, or its `const`'s value), and
/// whether the macro is the first argument of a raw call.
fn named_in_source() -> Vec<(String, String, bool)> {
    let mut named = Vec::new();
    for (file, code) in sources() {
        for (at, _) in code.match_indices(MACRO) {
            let argument = code[at + MACRO.len()..].trim_start();
            let name = if let Some(literal) = argument.strip_prefix('"') {
                literal[..literal.find('"').unwrap()].to_owned()
            } else {
                let end = argument
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .unwrap();
                let constant_name = &argument[..end];
                constant(&code, constant_name)
                    .unwrap_or_else(|| {
                        panic!("{file}: {constant_name} is no `const` of `&str` here")
                    })
                    .to_owned()
            };
            let raw = code[..at].trim_end().ends_with(RAW_CALL);
            named.push((file.clone(), name, raw));
        }
    }
    named
}

#[test]
fn every_native_the_framework_names_is_found_once_as_the_entry_a_search_gives() {
    let named = named_in_source();
    assert!(
        !named.is_empty(),
        "no call site names a native with the macro"
    );
    let table = romevi_natives::table();
    for (file, name, raw) in named {
        let searched = table
            .find(&name)
            .unwrap_or_else(|| panic!("{file}: this game build has no native {name}"));
        assert_eq!(searched.framework_refusal(), None, "{file}: {name}");
        // A native refused to resources runs only on the raw path, which reads no refusal.
        assert!(
            !searched.framework_only || raw,
            "{file}: {name} is framework-only: call it with `raw`"
        );
        let name: &'static str = Box::leak(name.into_boxed_str());
        let site: &'static NamedNative = Box::leak(Box::new(NamedNative::new(name)));
        let first = site.native();
        assert!(same(first, Some(searched)), "{file}: {name}");
        // Kept: the second use gives the same entry without a search.
        assert!(same(site.native(), first), "{file}: {name}");
        // A plain name finds the same entry too.
        assert!(same(NativeName::native(name), first), "{file}: {name}");
        assert_eq!(NativeName::name(site), name);
    }
}

#[test]
fn the_framework_s_own_calls_name_their_native_with_the_macro() {
    for (file, code) in sources() {
        if PORTED.iter().any(|ported| file.starts_with(ported)) || file.ends_with("tests.rs") {
            continue;
        }
        for call in CALLS {
            for (at, _) in code.match_indices(call) {
                let argument = code[at + call.len()..].trim_start();
                assert!(
                    !argument.starts_with('"'),
                    "{file}: {call}{} names its native as plain text: name it with the macro",
                    &argument[..argument.find(',').unwrap_or(argument.len())]
                );
            }
        }
    }
}

#[test]
fn a_name_the_table_lacks_is_kept_as_none() {
    let site: &'static NamedNative = Box::leak(Box::new(NamedNative::new("NO_SUCH_NATIVE")));
    assert!(site.native().is_none());
    assert!(site.native().is_none());
    assert_eq!(NativeName::name(site), "NO_SUCH_NATIVE");
}
