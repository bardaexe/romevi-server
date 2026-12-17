// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let root = std::env::temp_dir().join(format!(
            "romevi-builtin-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn set(name: &str, value: &str) -> Vec<(String, String)> {
    vec![(name.to_owned(), value.to_owned())]
}

#[test]
fn the_character_creator_is_on_unless_the_owner_turns_it_off() {
    assert!(character_creator(&[]));
    assert!(character_creator(&set(CHARACTER_CREATOR, "on")));
    assert!(!character_creator(&set(CHARACTER_CREATOR, "off")));
    assert!(!character_creator(&set(CHARACTER_CREATOR, "0")));
    assert!(character_creator(&set("other", "off")));
    let mut twice = set(CHARACTER_CREATOR, "off");
    twice.extend(set(CHARACTER_CREATOR, "yes"));
    assert!(character_creator(&twice), "the last line counts");
    let setting = SETTINGS[0];
    assert_eq!(setting.when, When::Start);
    assert!(setting.check("off").is_ok());
    assert!(setting.check("maybe").is_err());
}

#[test]
fn the_character_creator_starts_first_from_memory() {
    let folder = Folder::new();
    let mut assets = Assets::new();
    let mut starts = vec!["arena".to_owned(), CHARACTER.to_owned()];
    assert_eq!(
        add(&folder.0, &[], &mut assets, &mut starts),
        vec![CHARACTER]
    );
    assert_eq!(starts, vec![CHARACTER.to_owned(), "arena".to_owned()]);
    let files = &assets[CHARACTER];
    assert_eq!(files.len(), CHARACTER_FILES.len());
    for (path, bytes) in CHARACTER_FILES {
        assert_eq!(files[*path].as_slice(), *bytes, "{path}");
    }
}

#[test]
fn the_owner_s_own_copy_or_the_setting_keeps_the_built_in_out() {
    let folder = Folder::new();
    let off = set(CHARACTER_CREATOR, "off");
    let (mut assets, mut starts) = (Assets::new(), vec!["arena".to_owned()]);
    assert!(add(&folder.0, &off, &mut assets, &mut starts).is_empty());
    assert!(assets.is_empty());
    assert_eq!(starts, vec!["arena".to_owned()]);
    // A folder of the same name, in a category too, runs in its place.
    std::fs::create_dir_all(folder.0.join("[mine]").join(CHARACTER)).unwrap();
    std::fs::write(
        folder.0.join("[mine]").join(CHARACTER).join("manifest.lua"),
        "scripts { 'server.lua' }",
    )
    .unwrap();
    assert!(add(&folder.0, &[], &mut assets, &mut starts).is_empty());
    assert!(assets.is_empty());
    // So does a portal asset of that name.
    let empty = Folder::new();
    let mut portal = Assets::from([(CHARACTER.to_owned(), Default::default())]);
    assert!(add(&empty.0, &[], &mut portal, &mut starts).is_empty());
    assert!(portal[CHARACTER].is_empty());
}

#[test]
fn export_writes_the_embedded_files_and_never_over_a_folder() {
    let folder = Folder::new();
    let written = export(CHARACTER, &folder.0).unwrap();
    assert_eq!(written.len(), CHARACTER_FILES.len());
    for (path, bytes) in CHARACTER_FILES {
        let on_disk = std::fs::read(folder.0.join(CHARACTER).join(path)).unwrap();
        assert_eq!(on_disk.as_slice(), *bytes, "{path}");
    }
    let again = export(CHARACTER, &folder.0).unwrap_err().to_string();
    assert!(again.contains("is there already"), "{again}");
    let unknown = export("nothing", &folder.0).unwrap_err().to_string();
    assert!(unknown.contains("no built-in resource"), "{unknown}");
}

/// Every file of `folder`, as paths in it with `/`, sorted.
fn on_disk(folder: &Path, under: &str, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if under.is_empty() {
            name
        } else {
            format!("{under}/{name}")
        };
        if entry.path().is_dir() {
            on_disk(&entry.path(), &path, found);
        } else {
            found.push(path);
        }
    }
}

#[test]
fn the_embedded_files_are_the_folder_s() {
    let folder =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../builtin/resources/character");
    let mut found = Vec::new();
    on_disk(&folder, "", &mut found);
    found.sort();
    let mut embedded: Vec<String> = CHARACTER_FILES
        .iter()
        .map(|(path, _)| (*path).to_owned())
        .collect();
    embedded.sort();
    assert_eq!(
        embedded, found,
        "list every file of the folder in CHARACTER_FILES, and only those"
    );
}
