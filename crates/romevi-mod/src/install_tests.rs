// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;

use serde_json::json;
use sha2::{Digest, Sha256};

use super::*;
use crate::manifest::testing::TestKey;
use crate::package::{IN_GAME, hex};

const LAUNCHER: &str = "launcher/romevi.exe";
const URL: &str = "https://files.romevi.net/mod.zip";

/// A home of its own, removed at the end.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        Self(folder)
    }

    fn file(&self, version: &str, path: &str) -> PathBuf {
        inside(&self.0.join(VERSIONS).join(version), path).unwrap()
    }

    fn making(&self) -> PathBuf {
        self.0.join(VERSIONS).join(MAKING)
    }

    fn bring(&self, feed: &Feed) -> Result<Brought, Why> {
        let key = TestKey::new(1).public();
        bring(&self.0, &[&key], feed, &|_| None, &|_| {})
    }

    /// The version the next start takes.
    fn next(&self) -> Option<String> {
        let key = TestKey::new(1).public();
        let (found, _) = installed::newest(&versions::versions(&self.0), &[&key]);
        found.map(|package| package.version)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn files_of(version: &str) -> Vec<(String, String)> {
    let paths = [IN_GAME[0], IN_GAME[1], LAUNCHER, "framework/nui/a.exe"];
    let file = |path: &str| (path.to_owned(), format!("{path} of {version}").repeat(50));
    paths.into_iter().map(file).collect()
}

fn zip_of(files: &[(String, String)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let how = zip::write::SimpleFileOptions::default();
    for (path, content) in files {
        zip.start_file(path.as_str(), how).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.start_file("SHA256SUMS", how).unwrap();
    zip.write_all(b"the portal's to read").unwrap();
    zip.finish().unwrap().into_inner()
}

/// A stand-in for the portal.
struct Feed {
    answer: Option<serde_json::Value>,
    package: Vec<u8>,
    /// The connection breaks after so many bytes of an answer.
    breaks_after: Cell<Option<u64>>,
    /// It can begin in the middle.
    ranges: bool,
    asked: RefCell<Vec<u64>>,
}

impl Feed {
    fn of(package: Vec<u8>, payload: serde_json::Value, key: &TestKey) -> Self {
        Self {
            answer: Some(json!({ "manifest": key.sign(&payload), "url": URL })),
            package,
            breaks_after: Cell::new(None),
            ranges: true,
            asked: RefCell::default(),
        }
    }

    fn new(version: &str) -> Self {
        let package = zip_of(&files_of(version));
        let payload = payload(version, &package);
        Self::of(package, payload, &TestKey::new(1))
    }
}

fn payload(version: &str, package: &[u8]) -> serde_json::Value {
    let files: Vec<serde_json::Value> = (files_of(version).iter())
        .map(|(path, content)| json!({ "path": path, "sha256": hex(&Sha256::digest(content)) }))
        .collect();
    json!({ "format": 1, "product": "mod", "channel": "release", "platform": "windows",
        "version": version, "files": files, "package": { "name": "romevi-mod-windows.zip",
            "size": package.len(), "sha256": hex(&Sha256::digest(package)) } })
}

impl Source for Feed {
    fn newest(&self) -> Result<Option<Vec<u8>>, Why> {
        Ok(self
            .answer
            .as_ref()
            .map(|answer| answer.to_string().into_bytes()))
    }

    fn package(&self, url: &str, from: u64) -> Result<(u64, Box<dyn Read + '_>), Why> {
        assert_eq!(url, URL);
        self.asked.borrow_mut().push(from);
        let at = if self.ranges { from } else { 0 };
        let rest = Cursor::new(&self.package[at as usize..]);
        let most = self.breaks_after.take().unwrap_or(u64::MAX);
        Ok((at, Box::new(rest.take(most))))
    }
}

#[test]
fn an_empty_home_gets_the_version_whole_and_a_second_look_brings_nothing() {
    let home = Home::new("romevi-bring-first");
    let feed = Feed::new("1.0.0");
    let steps = RefCell::new(Vec::new());
    let key = TestKey::new(1).public();
    let tell = |step| steps.borrow_mut().push(step);
    let brought = bring(&home.0, &[&key], &feed, &|_| None, &tell);
    assert_eq!(brought, Ok(Brought::Version("1.0.0".into())));
    assert_eq!(home.next().as_deref(), Some("1.0.0"));
    for (path, content) in files_of("1.0.0") {
        let laid = std::fs::read_to_string(home.file("1.0.0", &path)).unwrap();
        assert_eq!(laid, content);
    }
    assert!(!home.file("1.0.0", "SHA256SUMS").exists());
    assert!(!home.making().exists());
    let size = feed.package.len() as u64;
    let whole = Step::Downloading { done: size, size };
    assert_eq!(steps.borrow().last_chunk(), Some(&[whole, Step::Unpacking]));
    assert!(matches!(home.bring(&feed), Ok(Brought::Nothing(_))));
    assert_eq!(*feed.asked.borrow(), [0]);
}

#[test]
fn a_broken_download_goes_on_where_it_stopped() {
    let home = Home::new("romevi-bring-resume");
    let feed = Feed::new("1.0.0");
    feed.breaks_after.set(Some(100));
    assert_eq!(home.bring(&feed), Err(Why::Lost));
    assert_eq!(home.next(), None);
    assert_eq!(home.bring(&feed), Ok(Brought::Version("1.0.0".into())));
    assert_eq!(*feed.asked.borrow(), [0, 100]);
}

#[test]
fn a_place_that_cannot_go_on_begins_anew() {
    let home = Home::new("romevi-bring-anew");
    let mut feed = Feed::new("1.0.0");
    feed.ranges = false;
    feed.breaks_after.set(Some(100));
    assert_eq!(home.bring(&feed), Err(Why::Lost));
    assert_eq!(home.bring(&feed), Ok(Brought::Version("1.0.0".into())));
}

#[test]
fn a_part_that_was_spoilt_or_is_of_another_version_is_not_used() {
    let home = Home::new("romevi-bring-spoilt");
    let feed = Feed::new("1.0.0");
    feed.breaks_after.set(Some(100));
    assert_eq!(home.bring(&feed), Err(Why::Lost));
    std::fs::write(home.making().join(PART), [0; 100]).unwrap();
    assert_eq!(home.bring(&feed), Ok(Brought::Version("1.0.0".into())));
    assert_eq!(*feed.asked.borrow(), [0, 100, 0]);
    // The portal offers a newer one before the part is whole.
    let feed = Feed::new("1.0.1");
    feed.breaks_after.set(Some(100));
    assert_eq!(home.bring(&feed), Err(Why::Lost));
    let feed = Feed::new("1.0.2");
    assert_eq!(home.bring(&feed), Ok(Brought::Version("1.0.2".into())));
    assert_eq!(*feed.asked.borrow(), [0]);
}

#[test]
fn nothing_unsigned_or_changed_is_laid() {
    let home = Home::new("romevi-bring-unsigned");
    let version = "1.0.0";
    let package = zip_of(&files_of(version));
    let (ours, stranger) = (TestKey::new(1), TestKey::new(2));
    let refused = |feed: Feed, downloads: usize| {
        let brought = home.bring(&feed);
        assert!(matches!(brought, Err(Why::NotSigned(_))), "{brought:?}");
        assert_eq!(feed.asked.borrow().len(), downloads);
        assert_eq!(versions::versions(&home.0), []);
        assert!(!home.making().exists());
    };
    let signed = payload(version, &package);
    refused(Feed::of(package.clone(), signed.clone(), &stranger), 0);
    for (field, value) in [
        ("/channel", json!("dev")),
        ("/product", json!("client")),
        ("/version", json!("..")),
        ("/version", json!("1-/../..")),
        ("/package/size", json!(0)),
        ("/package/size", json!(1u64 << 40)),
        ("/package/name", json!("other.zip")),
        ("/files/0/path", json!("framework/other.dll")),
        ("/files/3/path", json!("../../a.exe")),
    ] {
        let mut other = signed.clone();
        *other.pointer_mut(field).unwrap() = value;
        refused(Feed::of(package.clone(), other, &ours), 0);
    }
    // Bytes that are not the ones of the manifest, and a package of other files than it names.
    let mut changed = package.clone();
    changed[50] ^= 1;
    refused(Feed::of(changed, signed, &ours), 1);
    let mut fewer = files_of(version);
    fewer.pop();
    let mut more = files_of(version);
    more.push(("framework/more.dll".into(), "more".into()));
    let mut other = files_of(version);
    other[0].1 = "other".into();
    for files in [fewer, more, other] {
        let package = zip_of(&files);
        let signed = payload(version, &package);
        refused(Feed::of(package, signed, &ours), 1);
    }
}

#[test]
fn an_older_version_is_never_laid() {
    let home = Home::new("romevi-bring-older");
    home.bring(&Feed::new("1.0.1")).unwrap();
    assert!(matches!(
        home.bring(&Feed::new("1.0.0")),
        Ok(Brought::Nothing(_))
    ));
    // Not when the newer one is broken either.
    std::fs::write(home.file("1.0.1", IN_GAME[0]), "something else").unwrap();
    assert!(matches!(
        home.bring(&Feed::new("1.0.0")),
        Ok(Brought::Nothing(_))
    ));
    // A folder nobody signed counts for nothing.
    std::fs::create_dir_all(home.0.join(VERSIONS).join("9.0.0")).unwrap();
    let newer = home.bring(&Feed::new("1.0.2"));
    assert_eq!(newer, Ok(Brought::Version("1.0.2".into())));
}

#[test]
fn a_broken_version_is_put_right() {
    let home = Home::new("romevi-bring-repair");
    let feed = Feed::new("1.0.0");
    home.bring(&feed).unwrap();
    std::fs::remove_file(home.file("1.0.0", IN_GAME[1])).unwrap();
    std::fs::write(home.file("1.0.0", "launcher/version.dll"), "planted").unwrap();
    assert_eq!(home.next(), None);
    assert_eq!(home.bring(&feed), Ok(Brought::Version("1.0.0".into())));
    assert_eq!(home.next().as_deref(), Some("1.0.0"));
    assert!(!home.file("1.0.0", "launcher/version.dll").exists());
}

/// Windows lets nobody move a folder a game runs from.
#[cfg(windows)]
#[test]
fn a_version_in_the_game_gets_its_wrong_files_back_in_place() {
    let home = Home::new("romevi-bring-in-use");
    let feed = Feed::new("1.0.0");
    home.bring(&feed).unwrap();
    let key = TestKey::new(1).public();
    let folder = home.0.join(VERSIONS).join("1.0.0");
    let in_the_game = installed::open(&folder, "1.0.0", &[&key]).unwrap();
    std::fs::write(home.file("1.0.0", LAUNCHER), "something else").unwrap();
    std::fs::write(home.file("1.0.0", "launcher/version.dll"), "planted").unwrap();
    assert!(in_the_game.lacks_its_program(&[&key]));
    assert_eq!(home.bring(&feed), Ok(Brought::Version("1.0.0".into())));
    assert!(!in_the_game.lacks_its_program(&[&key]));
}

#[test]
fn a_full_disk_leaves_nothing_behind() {
    let home = Home::new("romevi-bring-full");
    let feed = Feed::new("1.0.0");
    let key = TestKey::new(1).public();
    let room = |free: u64| move |_: &Path| Some(free);
    let brought = bring(&home.0, &[&key], &feed, &room(100), &|_| {});
    assert_eq!(brought, Err(Why::DiskFull));
    assert!(feed.asked.borrow().is_empty());
    assert!(!home.making().exists());
    let full = std::io::Error::from(std::io::ErrorKind::StorageFull);
    assert_eq!(Why::from(full), Why::DiskFull);
}

#[test]
fn a_portal_without_a_version_and_a_version_made_here_change_nothing() {
    let home = Home::new("romevi-bring-none");
    let mut feed = Feed::new("1.0.0");
    let answer = feed.answer.take();
    assert!(matches!(home.bring(&feed), Ok(Brought::Nothing(_))));
    feed.answer = Some(json!([{ "product": "mod" }]));
    assert_eq!(home.bring(&feed), Err(Why::Answer));
    // One made on this PC follows no feed.
    let mut local = payload("0.0.1", b"");
    local["channel"] = json!("local");
    let folder = home.0.join(VERSIONS).join("0.0.1");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(MANIFEST), TestKey::new(1).sign(&local)).unwrap();
    feed.answer = answer;
    assert!(matches!(home.bring(&feed), Ok(Brought::Nothing(_))));
}

/// Two programs of ROME VI never write the home at once.
#[cfg(windows)]
#[test]
fn one_program_brings_at_a_time() {
    let home = Home::new("romevi-bring-turn");
    std::fs::create_dir_all(&home.0).unwrap();
    let turn = Turn::take(&home.0).unwrap();
    assert_eq!(home.bring(&Feed::new("1.0.0")), Ok(Brought::Another));
    drop(turn);
    std::fs::create_dir_all(home.making()).unwrap();
    tidy(&home.0);
    assert!(!home.making().exists());
}
