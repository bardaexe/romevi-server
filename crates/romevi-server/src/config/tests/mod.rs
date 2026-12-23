// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reading server.toml: what the files say, and what is wrong with them.
use super::*;
use crate::console::REGISTRY;
use std::fs;

mod files;
mod permissions;
mod values;
mod wrong;

/// A folder of its own under the system's temporary folder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!(
            "romevi-config-test-{:016x}",
            u64::from_le_bytes(random)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// Writes each file, making the folders it is in.
    fn with(files: &[(&str, &str)]) -> Self {
        let folder = Self::new();
        for (name, text) in files {
            folder.write(name, text);
        }
        folder
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
    }

    /// What a server started in this folder reads.
    fn load(&self) -> anyhow::Result<Settings> {
        Settings::load(&self.0.join(CONFIG_FILE), &REGISTRY)
    }

    /// Everything wrong in this folder, a line each.
    fn problems(&self) -> Vec<String> {
        let error = self.load().expect_err("it has a problem");
        let problems: Problems = error.downcast().expect("the error is the problems");
        problems.lines().to_vec()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// server.toml with `text`.
fn read_one(text: &str) -> Settings {
    match Settings::check_text(CONFIG_FILE, text, &REGISTRY) {
        Ok(settings) => settings,
        Err(problems) => panic!("{text}\n{problems}"),
    }
}

/// The problems of a server.toml with `text`, a line each.
fn problems_of(text: &str) -> Vec<String> {
    problems_in(CONFIG_FILE, text)
}

/// The problems of a file called `name` with `text`, a line each.
fn problems_in(name: &str, text: &str) -> Vec<String> {
    let problems = Settings::check_text(name, text, &REGISTRY).expect_err(text);
    problems.lines().to_vec()
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}
