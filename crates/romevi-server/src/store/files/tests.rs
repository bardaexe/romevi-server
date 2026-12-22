// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's files on a real folder: names, limits, whole writes, listing and removal.

use super::{Area, Kept, Limits};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A folder of every resource's files, removed afterwards.
struct Base(PathBuf);

impl Base {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-files-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn area(&self, resource: &str) -> Area {
        Area::new(&self.0, resource).unwrap()
    }
}

impl Drop for Base {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const LIMITS: Limits = Limits {
    file: 100,
    resource: 250,
    count: 3,
};

fn kept(name: &str, size: u64) -> Kept {
    Kept {
        name: name.into(),
        size,
    }
}

#[test]
fn a_file_written_reads_back_and_lists_with_its_size() {
    let base = Base::new();
    let area = base.area("maps");
    assert_eq!(area.read("a.json", &LIMITS).unwrap(), None);
    assert!(!area.exists("a.json").unwrap());
    area.write("a.json", b"{}", &LIMITS).unwrap();
    area.write("race/one.bin", &[0, 255, 7], &LIMITS).unwrap();
    assert_eq!(area.read("a.json", &LIMITS).unwrap().unwrap(), b"{}");
    assert_eq!(
        area.read("race/one.bin", &LIMITS).unwrap().unwrap(),
        [0, 255, 7]
    );
    assert!(area.exists("race/one.bin").unwrap());
    // A folder is not a file.
    assert!(!area.exists("race").unwrap());
    assert_eq!(
        area.list(None, &LIMITS).unwrap(),
        [kept("a.json", 2), kept("race/one.bin", 3)]
    );
    assert_eq!(
        area.list(Some("race"), &LIMITS).unwrap(),
        [kept("race/one.bin", 3)]
    );
    assert!(area.list(Some("nowhere"), &LIMITS).unwrap().is_empty());
    // Kept outside the resource's folder, in its own folder of the base.
    assert!(base.0.join("maps").join("race").join("one.bin").is_file());
}

#[test]
fn each_resource_has_its_own_files() {
    let base = Base::new();
    base.area("first").write("a.txt", b"one", &LIMITS).unwrap();
    assert_eq!(base.area("second").read("a.txt", &LIMITS).unwrap(), None);
    for resource in ["", "..", ".", "a/b", "/abs"] {
        assert!(Area::new(&base.0, resource).is_err(), "{resource:?}");
    }
}

#[test]
fn a_write_replaces_the_file_whole_and_leaves_nothing_beside_it() {
    let base = Base::new();
    let area = base.area("r");
    area.write("a.txt", b"first and longer", &LIMITS).unwrap();
    area.write("a.txt", b"second", &LIMITS).unwrap();
    assert_eq!(area.read("a.txt", &LIMITS).unwrap().unwrap(), b"second");
    let names: Vec<_> = std::fs::read_dir(base.0.join("r"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["a.txt"]);
}

#[test]
fn a_file_being_written_is_never_listed() {
    let base = Base::new();
    let area = base.area("r");
    area.write("a.txt", b"1", &LIMITS).unwrap();
    // What a write stopped half way (the server stopped) leaves.
    std::fs::write(base.0.join("r").join(".b.txt.tmp"), b"half").unwrap();
    assert_eq!(area.list(None, &LIMITS).unwrap(), [kept("a.txt", 1)]);
}

#[test]
fn a_write_passes_over_a_name_taken_beside_it_and_leaves_it_alone() {
    let base = Base::new();
    let area = base.area("r");
    area.write("a.txt", b"1", &LIMITS).unwrap();
    // What a stopped write left, and a folder, where a write would first put its file.
    let left = base.0.join("r").join(".a.txt.tmp");
    std::fs::write(&left, b"left").unwrap();
    std::fs::create_dir(base.0.join("r").join(".a.txt.1.tmp")).unwrap();
    area.write("a.txt", b"second", &LIMITS).unwrap();
    assert_eq!(area.read("a.txt", &LIMITS).unwrap().unwrap(), b"second");
    assert_eq!(std::fs::read(&left).unwrap(), b"left");
    assert!(base.0.join("r").join(".a.txt.1.tmp").is_dir());
    assert!(!base.0.join("r").join(".a.txt.2.tmp").exists());
}

#[test]
fn a_write_fails_whole_when_every_name_beside_it_is_taken() {
    let base = Base::new();
    let area = base.area("r");
    area.write("a.txt", b"first", &LIMITS).unwrap();
    let folder = base.0.join("r");
    std::fs::write(folder.join(".a.txt.tmp"), b"").unwrap();
    for attempt in 1..super::area::TEMPORARY_TRIES {
        std::fs::write(folder.join(format!(".a.txt.{attempt}.tmp")), b"").unwrap();
    }
    assert!(area.write("a.txt", b"second", &LIMITS).is_err());
    assert_eq!(area.read("a.txt", &LIMITS).unwrap().unwrap(), b"first");
    // Every file that was there is still there: none was removed.
    let count = std::fs::read_dir(&folder).unwrap().count();
    assert_eq!(count, super::area::TEMPORARY_TRIES + 1);
}

#[test]
fn the_limits_hold_and_say_which() {
    let base = Base::new();
    let area = base.area("r");
    let why = area
        .write("big", &[0; 101], &LIMITS)
        .unwrap_err()
        .to_string();
    assert!(why.contains("largest file"), "{why}");
    area.write("a", &[0; 100], &LIMITS).unwrap();
    area.write("b", &[0; 100], &LIMITS).unwrap();
    let why = area.write("c", &[0; 51], &LIMITS).unwrap_err().to_string();
    assert!(why.contains("together"), "{why}");
    area.write("c", &[0; 50], &LIMITS).unwrap();
    let why = area.write("d", b"", &LIMITS).unwrap_err().to_string();
    assert!(why.contains("3 files"), "{why}");
    // Replacing a file counts only its new size, and no new file.
    area.write("a", &[0; 10], &LIMITS).unwrap();
    area.write("c", &[0; 100], &LIMITS).unwrap();
    // A file left there larger than the limit is not read whole.
    std::fs::write(base.0.join("r").join("e"), [0; 101]).unwrap();
    assert!(area.read("e", &LIMITS).is_err());
}

#[test]
fn removing_a_file_removes_the_folders_it_leaves_empty() {
    let base = Base::new();
    let area = base.area("r");
    area.write("a/b/c.txt", b"x", &LIMITS).unwrap();
    area.write("a/d.txt", b"y", &LIMITS).unwrap();
    assert!(area.delete("a/b/c.txt").unwrap());
    assert!(!area.delete("a/b/c.txt").unwrap());
    assert!(!base.0.join("r").join("a").join("b").exists());
    assert!(area.delete("a/d.txt").unwrap());
    assert!(!base.0.join("r").join("a").exists());
    // The resource's own folder stays.
    assert!(base.0.join("r").is_dir());
    // A folder is not removed as a file.
    area.write("f/g.txt", b"z", &LIMITS).unwrap();
    assert!(!area.delete("f").unwrap());
}

#[test]
fn a_bad_name_or_a_name_in_the_way_is_refused() {
    let base = Base::new();
    let area = base.area("r");
    for name in ["../x", "/etc/passwd", "C:/x", "con", "a\\b", ""] {
        assert!(area.write(name, b"1", &LIMITS).is_err(), "{name:?}");
        assert!(area.read(name, &LIMITS).is_err(), "{name:?}");
        assert!(area.delete(name).is_err(), "{name:?}");
    }
    assert!(!base.0.join("x").exists());
    area.write("a/b", b"1", &LIMITS).unwrap();
    // `a` is a folder, and `a/b` a file: neither can be made the other.
    assert!(area.write("a", b"1", &LIMITS).is_err());
    assert!(area.write("a/b/c", b"1", &LIMITS).is_err());
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_folder_is_not_followed() {
    let base = Base::new();
    let outside = base.0.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret"), b"no").unwrap();
    let area = base.area("r");
    area.write("x", b"1", &LIMITS).unwrap();
    std::os::unix::fs::symlink(&outside, base.0.join("r").join("out")).unwrap();
    assert!(area.read("out/secret", &LIMITS).is_err());
    assert!(area.write("out/new", b"1", &LIMITS).is_err());
    assert!(!outside.join("new").exists());
    assert_eq!(area.list(None, &LIMITS).unwrap(), [kept("x", 1)]);
}

#[cfg(unix)]
#[test]
fn a_link_where_a_write_puts_its_file_first_is_never_written_through() {
    let base = Base::new();
    let outside = base.0.join("outside");
    std::fs::write(&outside, b"keep").unwrap();
    let area = base.area("r");
    area.write("a.txt", b"1", &LIMITS).unwrap();
    let link = base.0.join("r").join(".a.txt.tmp");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    area.write("a.txt", b"second", &LIMITS).unwrap();
    assert_eq!(std::fs::read(&outside).unwrap(), b"keep");
    assert_eq!(area.read("a.txt", &LIMITS).unwrap().unwrap(), b"second");
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}
