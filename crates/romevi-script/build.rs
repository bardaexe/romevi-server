// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Lists the API's Lua files (`src/api/*.lua`) for the runtime: `class.lua` first, the others in
//! name order. A new class is a new file there, and nothing else to register.
use std::{env, fs, path::PathBuf};

fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets it")).join("src/api");
    println!("cargo:rerun-if-changed=src/api");
    let mut names: Vec<String> = fs::read_dir(&dir)
        .expect("src/api exists")
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            name.ends_with(".lua").then_some(name)
        })
        .collect();
    names.sort_by_key(|name| (name != "class.lua", name.clone()));
    let mut out = String::from(
        "/// The API's Lua files, in the order they run.\nconst API_FILES: &[(&str, &str)] = &[\n",
    );
    for name in names {
        let path = dir.join(&name);
        println!("cargo:rerun-if-changed={}", path.display());
        out.push_str(&format!(
            "    ({name:?}, include_str!({:?})),\n",
            path.display().to_string().replace('\\', "/")
        ));
    }
    out.push_str("];\n");
    let target = PathBuf::from(env::var("OUT_DIR").expect("cargo sets it")).join("api_files.rs");
    fs::write(target, out).expect("OUT_DIR is writable");
}
