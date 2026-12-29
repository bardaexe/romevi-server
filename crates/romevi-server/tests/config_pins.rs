// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pins of the starter configuration (refactor stage S0): `server.example.toml`,
//! `permissions.example.toml`, `secrets.example.toml`, `mods.example.toml` and the resource `spawnmanager`, as
//! `romevi-server init` writes them and the server reads them at start, in `docs/design/refactor/pins/config.txt`. What the server makes of the owner's
//! files must not change while its code moves. When a change is meant, write the file again
//! and commit it with the change:
//!
//! ```text
//! ROMEVI_PIN_WRITE=1 cargo test -p romevi-server --test config_pins
//! ```

use std::path::{Path, PathBuf};

use romevi_server::{config::Settings, console::REGISTRY};

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/design/refactor/pins/config.txt"
);
const KEYS_GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/design/refactor/pins/server-toml-keys.txt"
);
const WRITE: &str = "ROMEVI_PIN_WRITE=1 cargo test -p romevi-server --test config_pins";
/// The repository's folder, where the starters are.
const REPOSITORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// Each starter as it is written, and the file it comes from.
const STARTERS: [(&str, &str); 6] = [
    ("server.toml", "server.example.toml"),
    ("permissions.toml", "permissions.example.toml"),
    ("secrets.toml", "secrets.example.toml"),
    ("mods.toml", "mods.example.toml"),
    (
        "resources/spawnmanager/manifest.toml",
        "templates/resources/spawnmanager/manifest.toml",
    ),
    (
        "resources/spawnmanager/server.lua",
        "templates/resources/spawnmanager/server.lua",
    ),
];

/// Compare with the golden file, or write it when `ROMEVI_PIN_WRITE=1`.
fn golden(path: &str, write: &str, actual: &str) {
    if std::env::var("ROMEVI_PIN_WRITE").as_deref() == Ok("1") {
        std::fs::write(path, actual).unwrap_or_else(|e| panic!("writing {path}: {e}"));
        return;
    }
    let expected = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("reading {path}: {e}; write it with `{write}`"))
        .replace("\r\n", "\n");
    if expected == actual {
        return;
    }
    let (mut want, mut got) = (expected.lines(), actual.lines());
    for number in 1.. {
        let (a, b) = (want.next(), got.next());
        if a != b {
            panic!(
                "{path} differs at line {number}:\n  pinned: {a:?}\n  now:    {b:?}\n\
                 If the change is meant, run `{write}` and commit the file with the change."
            );
        }
    }
}

/// `path` under `root`, with `/` between its parts, so the text is the same on every machine.
fn shown(root: &Path, path: &Path) -> PathBuf {
    let relative = path.strip_prefix(root).unwrap_or_else(|_| {
        panic!("{} is not under {}", path.display(), root.display());
    });
    let parts: Vec<String> = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    PathBuf::from(format!("<config>/{}", parts.join("/")))
}

#[test]
fn the_starter_files_read_as_pinned() {
    // A folder of this test's own, made fresh: what `romevi-server init` makes.
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("config_pins");
    let _ = std::fs::remove_dir_all(&folder);
    let written = Settings::initialize(&folder).unwrap();
    assert_eq!(written, STARTERS.map(|(file, _)| folder.join(file)));
    // The starters are the repository's example files, as they are.
    for (file, example) in STARTERS {
        assert_eq!(
            std::fs::read(folder.join(file)).unwrap(),
            std::fs::read(Path::new(REPOSITORY).join(example)).unwrap(),
            "{file} is written as {example}"
        );
    }

    let mut settings = Settings::load(&folder.join("server.toml"), &REGISTRY).unwrap();
    let root = folder.canonicalize().unwrap();
    assert_eq!(settings.config_directory, root);
    for path in [
        &mut settings.config_directory,
        &mut settings.resources,
        &mut settings.accounts,
        &mut settings.script_database,
        &mut settings.world_database,
    ] {
        *path = shown(&root, path);
    }
    let text = format!("{settings:#?}\nlisten: {}\n", settings.listen());
    let _ = std::fs::remove_dir_all(&folder);
    golden(GOLDEN, WRITE, &text.replace("\r\n", "\n"));
}

/// Where server.toml has every setting and every key of the reader's own: a key that is
/// renamed or moved is a change for every owner, so it shows here.
#[test]
fn the_keys_of_server_toml_are_as_pinned() {
    let settings = REGISTRY.settings().map(|setting| {
        let secret = if setting.secret { ", a secret" } else { "" };
        format!(
            "{} = {}: {:?}, {:?}{secret}",
            setting.place, setting.name, setting.takes, setting.when
        )
    });
    let keys = REGISTRY.keys.iter().map(|key| {
        let console = key.console.unwrap_or("-");
        format!("{} = {console}: {:?}, {:?}", key.place, key.shape, key.when)
    });
    let mut lines: Vec<String> = settings.chain(keys).collect();
    lines.sort();
    golden(KEYS_GOLDEN, WRITE, &(lines.join("\n") + "\n"));
}
