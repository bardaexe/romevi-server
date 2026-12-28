// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `trying.json`: the programs being loaded, on disk while the game may still close over them. A
//! game that ends in its first minute without taking it away leaves the launcher a question for
//! the player before the next try.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Program;

const FILE: &str = "trying.json";

#[derive(Debug, Serialize, Deserialize)]
struct Trying {
    server: String,
    at: u64,
    mods: Vec<Tried>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Tried {
    id: String,
    name: String,
    version: String,
    sha256: String,
}

fn path(folder: &Path) -> PathBuf {
    folder.join(FILE)
}

/// The name of the first of `programs` a game closed over that nobody cleared since.
pub(super) fn pending(folder: &Path, programs: &[Program]) -> Option<String> {
    let bytes = match std::fs::read(path(folder)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return programs.first().map(|one| one.name.clone()),
    };
    // One that cannot be read says that something was tried, not what.
    let Ok(trying) = serde_json::from_slice::<Trying>(&bytes) else {
        return programs.first().map(|one| one.name.clone());
    };
    let tried = |one: &&Program| trying.mods.iter().any(|tried| tried.sha256 == one.sha256);
    programs.iter().find(tried).map(|one| one.name.clone())
}

/// `programs` are loaded now, for `server`.
pub(super) fn begin(folder: &Path, server: &str, programs: &[Program]) -> std::io::Result<()> {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let tried = |one: &Program| Tried {
        id: one.id.clone(),
        name: one.name.clone(),
        version: one.version.clone(),
        sha256: one.sha256.clone(),
    };
    let trying = Trying {
        server: server.to_owned(),
        at,
        mods: programs.iter().map(tried).collect(),
    };
    std::fs::write(path(folder), serde_json::to_vec(&trying)?)
}

/// The game goes on with them, or ends as games do. It says nothing: the process may be ending.
pub(super) fn over(folder: &Path) {
    let _ = std::fs::remove_file(path(folder));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_names_the_program_until_it_is_cleared() {
        let folder = std::env::temp_dir().join(format!("romevi-trying-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = |id: &str| Program {
            id: id.into(),
            name: id.to_uppercase(),
            version: "1".into(),
            sha256: romevi_mods::sha256(id.as_bytes()),
            entry: Vec::new(),
        };
        let (menu, other) = (program("menu"), program("other"));
        over(&folder);
        assert_eq!(pending(&folder, std::slice::from_ref(&menu)), None);
        begin(&folder, "a:1", std::slice::from_ref(&menu)).unwrap();
        let both = [other.clone(), menu];
        assert_eq!(pending(&folder, &both).as_deref(), Some("MENU"));
        assert_eq!(pending(&folder, std::slice::from_ref(&other)), None);
        std::fs::write(path(&folder), b"half").unwrap();
        assert!(pending(&folder, &[other]).is_some());
        over(&folder);
        assert_eq!(pending(&folder, &both), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
