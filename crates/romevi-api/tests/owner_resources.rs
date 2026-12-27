// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Compiles the scripts of a server's own resources, to see before an update that they still are
//! what the script runtime reads. Run by hand:
//!
//! ```text
//! ROMEVI_CHECK_RESOURCES=<server>/resources cargo test -p romevi-api --test owner_resources -- --ignored --nocapture
//! ```
//!
//! It opens each resource's manifest and the scripts and maps that manifest lists, inside the
//! folder and nothing else, runs no script, and writes nothing.
use romevi_api::examples::compiled;
use romevi_script::manifest::{self, Manifest};
use std::path::{Path, PathBuf};

/// The environment variable with the folder, which must be a server's `resources` folder.
const FOLDER: &str = "ROMEVI_CHECK_RESOURCES";
const RESOURCES: &str = "resources";

/// The resource folders below `folder`, through category folders (`[core]`), links left out.
fn resources(folder: &Path, found: &mut Vec<PathBuf>) {
    let mut folders: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    folders.sort();
    for path in folders {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('[') && name.ends_with(']') {
            resources(&path, found);
        } else {
            found.push(path);
        }
    }
}

/// What is wrong with the resource in `folder`, one line each, and how many scripts it has.
fn check(folder: &Path) -> (usize, Vec<String>) {
    let file = match manifest::find(|name| folder.join(name).is_file()) {
        Ok(Some(file)) => file,
        Ok(None) => return (0, Vec::new()),
        Err(wrong) => return (0, vec![wrong.to_string()]),
    };
    let text = std::fs::read(folder.join(file)).unwrap();
    let manifest = match Manifest::parse_file(file, &text) {
        Ok(manifest) => manifest,
        Err(error) => return (0, vec![error.to_string()]),
    };
    let mut problems = Vec::new();
    // The manifest allows only names below its folder (`check_path`).
    let scripts: Vec<&String> = manifest.scripts.iter().chain(&manifest.maps).collect();
    for path in &scripts {
        let result = match std::fs::read_to_string(folder.join(path)) {
            Ok(code) => compiled(&code, manifest.compatible_mode),
            Err(error) => Err(error.to_string()),
        };
        if let Err(why) = result {
            problems.push(format!("{path}: {why}"));
        }
    }
    (scripts.len(), problems)
}

#[test]
#[ignore = "reads the folder ROMEVI_CHECK_RESOURCES names"]
fn owner_resources_compile() {
    let folder = PathBuf::from(std::env::var_os(FOLDER).unwrap_or_else(|| panic!("set {FOLDER}")));
    assert!(
        folder.file_name().is_some_and(|name| name == RESOURCES),
        "{FOLDER} names a server's `{RESOURCES}` folder, not the server's own"
    );
    let mut found = Vec::new();
    resources(&folder, &mut found);
    let (mut scripts, mut problems) = (0, Vec::new());
    for resource in &found {
        let name = resource.file_name().unwrap_or_default().to_string_lossy();
        let (count, wrong) = check(resource);
        scripts += count;
        problems.extend(wrong.into_iter().map(|why| format!("{name}: {why}")));
    }
    println!("{scripts} scripts of {} folders compiled", found.len());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
