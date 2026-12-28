// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The judge against the table shared with the launcher, and against hostile packages. Every byte
//! is made here: marks of formats and zeros, nothing that runs.

use super::*;
use flate2::{Compression, Crc, write::DeflateEncoder};
use serde_json::Value;
use std::io::Write;

const TABLE: &str = include_str!("../../tests/packages.json");
const ROOM: u64 = 1 << 30;

/// One entry to write into a test ZIP, each part changeable on its own.
#[derive(Clone)]
struct Made {
    path: String,
    /// The name in its own header.
    own_path: String,
    bytes: Vec<u8>,
    packed: bool,
    flags: u16,
    attributes: u32,
    extra: Vec<u8>,
    /// What the headers say of its length instead of the truth.
    says: Option<u32>,
}

fn made(path: &str, bytes: &[u8]) -> Made {
    Made {
        path: path.into(),
        own_path: path.into(),
        bytes: bytes.to_vec(),
        packed: true,
        flags: 1 << 11,
        attributes: 0,
        extra: Vec::new(),
        says: None,
    }
}

/// The parts of a header that both have, from the flags to the lengths.
fn common(entry: &Made, crc: u32, packed: usize) -> Vec<u8> {
    let mut header = Vec::new();
    header.extend(entry.flags.to_le_bytes());
    header.extend(if entry.packed { 8u16 } else { 0 }.to_le_bytes());
    header.extend([0u8; 4]);
    header.extend(crc.to_le_bytes());
    header.extend((packed as u32).to_le_bytes());
    let size = entry.says.unwrap_or(entry.bytes.len() as u32);
    header.extend(size.to_le_bytes());
    header
}

/// A ZIP of `entries`, `between` put before each entry but the first.
fn zip_with(entries: &[Made], between: &[u8]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (index, entry) in entries.iter().enumerate() {
        if index > 0 {
            out.extend(between);
        }
        let mut crc = Crc::new();
        crc.update(&entry.bytes);
        let packed = if entry.packed {
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
            encoder.write_all(&entry.bytes).unwrap();
            encoder.finish().unwrap()
        } else {
            entry.bytes.clone()
        };
        let header = common(entry, crc.sum(), packed.len());
        let at = out.len() as u32;
        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend(20u16.to_le_bytes());
        out.extend(&header);
        out.extend((entry.own_path.len() as u16).to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(entry.own_path.as_bytes());
        out.extend(&packed);
        list.extend(0x0201_4b50u32.to_le_bytes());
        // Made on Unix, so that the attributes hold a mode.
        list.extend(0x0314u16.to_le_bytes());
        list.extend(20u16.to_le_bytes());
        list.extend(&header);
        list.extend((entry.path.len() as u16).to_le_bytes());
        list.extend((entry.extra.len() as u16).to_le_bytes());
        list.extend([0u8; 6]);
        list.extend(entry.attributes.to_le_bytes());
        list.extend(at.to_le_bytes());
        list.extend(entry.path.as_bytes());
        list.extend(&entry.extra);
    }
    let (at, count) = (out.len() as u32, entries.len() as u16);
    out.extend(&list);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

fn zip_of(entries: &[Made]) -> Vec<u8> {
    zip_with(entries, &[])
}

/// A texture dictionary's frame around zeros.
fn dictionary() -> Vec<u8> {
    let mut bytes = b"RSC8\x03\x1f\0\0\x10\0\0\0\0\0\0\0".to_vec();
    bytes.resize(32, 0);
    bytes
}

fn unhex(text: &str) -> Vec<u8> {
    let digit = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).unwrap();
    (0..text.len()).step_by(2).map(digit).collect()
}

/// The bytes of one file of the table.
fn bytes_of(file: &Value) -> Vec<u8> {
    if let Some(entries) = file["zip"].as_array() {
        let entries: Vec<Made> = entries
            .iter()
            .map(|entry| made(entry["path"].as_str().unwrap(), &bytes_of(entry)))
            .collect();
        return zip_of(&entries);
    }
    let mut bytes = unhex(file["hex"].as_str().unwrap_or_default());
    let zeros = file["zeros"].as_u64().unwrap_or_default() as usize;
    bytes.resize(bytes.len() + zeros, 0);
    bytes
}

fn word(verdict: &Verdict) -> &'static str {
    match verdict {
        Verdict::Files => "files",
        Verdict::Unsupported(_) => "unsupported",
        Verdict::Program(_) => "program",
        Verdict::Refused(_) => "refused",
    }
}

fn refused(bytes: &[u8]) -> bool {
    matches!(judge("a.zip", bytes, ROOM).verdict, Verdict::Refused(_))
}

#[test]
fn every_package_of_the_shared_table_is_judged_as_it_says() {
    let table: Value = serde_json::from_str(TABLE).unwrap();
    for package in table["packages"].as_array().unwrap() {
        let name = package["name"].as_str().unwrap();
        let judged = judge(name, &bytes_of(package), ROOM);
        let expect = package["expect"].as_str().unwrap();
        assert_eq!(
            word(&judged.verdict),
            expect,
            "{name}: {:?}",
            judged.verdict
        );
        assert!(expect != "files" || !judged.files.is_empty(), "{name}");
    }
}

#[test]
fn only_the_games_files_are_handed_on() {
    let package = zip_of(&[
        made("stream/", &[]),
        made("stream/a.ztd", &dictionary()),
        made("LICENSE", b"free"),
        made("mod.json", br#"{"id":"a"}"#),
    ]);
    let judged = judge("a.zip", &package, ROOM);
    assert_eq!(judged.verdict, Verdict::Files);
    assert_eq!(judged.files.len(), 1);
    assert_eq!(judged.files[0].bytes, dictionary());
    assert_eq!(judged.manifests.len(), 1);
    assert_eq!(judged.paths, ["stream/a.ztd", "LICENSE", "mod.json"]);
}

#[test]
fn a_package_that_two_readers_see_differently_is_refused() {
    let good = [made("a.ztd", &dictionary()), made("b.txt", b"hi")];
    assert!(!refused(&zip_of(&good)));
    let mut other_name = good.clone();
    other_name[1].own_path = "b.dll".into();
    assert!(refused(&zip_of(&other_name)));
    assert!(
        refused(&zip_with(&good, b"hidden")),
        "bytes between entries"
    );
    let mut before = b"MZ".to_vec();
    before.extend(zip_of(&good));
    assert_ne!(word(&judge("a.zip", &before, ROOM).verdict), "files");
    let mut after = zip_of(&good);
    after.extend(b"more");
    assert!(refused(&after), "bytes after the end");
    let mut second_name = good.clone();
    second_name[1].extra = [&0x7075u16.to_le_bytes()[..], &[1, 0, 1]].concat();
    assert!(refused(&zip_of(&second_name)));
    let mut in_two_ways = zip_of(&good);
    let end = in_two_ways.split_off(in_two_ways.len() - 22);
    let length = in_two_ways.len();
    in_two_ways.extend(&end[..20]);
    in_two_ways.extend(22u16.to_le_bytes());
    in_two_ways.extend(&end);
    assert!(in_two_ways.len() == length + 44 && refused(&in_two_ways));
}

#[test]
fn links_encryption_and_wrong_sizes_are_refused() {
    let mut link = made("a.ztd", b"/etc/passwd");
    link.attributes = 0xA1FF << 16;
    assert!(refused(&zip_of(&[link])));
    let mut locked = made("a.txt", b"hi");
    locked.flags |= 1;
    assert!(refused(&zip_of(&[locked])));
    for says in [1, 3, u32::MAX] {
        let mut wrong = made("a.txt", b"hi");
        wrong.says = Some(says);
        assert!(refused(&zip_of(&[wrong.clone()])), "{says}");
        wrong.packed = false;
        assert!(refused(&zip_of(&[wrong])), "{says}, stored");
    }
    let mut wrong_sum = zip_of(&[made("a.txt", b"hi")]);
    let last = wrong_sum.len() - 22 - 46 - 5 + 16;
    wrong_sum[last] ^= 1;
    assert!(refused(&wrong_sum));
}

#[test]
fn a_package_holds_only_so_much() {
    let many: Vec<Made> = (0..=MAX_ENTRIES)
        .map(|number| made(&format!("{number}.txt"), b""))
        .collect();
    assert!(refused(&zip_of(&many)));
    assert!(!matches!(
        unpack("a.zip", &zip_of(&many[1..]), ROOM),
        Err(Refusal::TooMany)
    ));
    // Each small enough, too much together, also when they lie in packages of their own.
    let big = made("a.txt", &[b'a'; 1000]);
    let inner = made("b.zip", &zip_of(std::slice::from_ref(&big)));
    let package = zip_of(&[big, inner]);
    assert!(matches!(
        judge("a.zip", &package, 1500).verdict,
        Verdict::Refused(_)
    ));
}

#[test]
fn a_programs_package_is_unpacked_whole_and_only_below_its_folder() {
    let package = zip_of(&[made("menu.asi", b"MZ"), made("menu.ini", b"a=1")]);
    let files = unpack("menu.zip", &package, ROOM).unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[1].bytes, b"a=1");
    let alone = unpack("menu.asi", b"MZ", ROOM).unwrap();
    assert_eq!(alone[0].path, "menu.asi");
    assert!(unpack("../menu.asi", b"MZ", ROOM).is_err());
    let leaves = zip_of(&[made("menu.asi", b"MZ"), made("../romevi.dll", b"MZ")]);
    assert!(unpack("menu.zip", &leaves, ROOM).is_err());
}

/// Cut, changed and random bytes never panic, and never pass as files when they are not whole.
#[test]
fn broken_packages_are_never_files() {
    let good = zip_of(&[made("a.ztd", &dictionary()), made("b.txt", b"hello")]);
    for length in 0..good.len() {
        assert_ne!(
            judge("a.zip", &good[..length], ROOM).verdict,
            Verdict::Files
        );
    }
    // A plain generator with a fixed start: the same bytes in every run.
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..2000 {
        let mut bytes = good.clone();
        let at = (next() % bytes.len() as u64) as usize;
        bytes[at] ^= (next() % 255 + 1) as u8;
        let judged = judge("a.zip", &bytes, ROOM);
        if judged.verdict == Verdict::Files {
            assert_eq!(judged.files.len(), 1);
            assert_eq!(judged.files[0].bytes.len(), 32);
        }
        let noise: Vec<u8> = (0..64).map(|_| next() as u8).collect();
        for name in ["a.zip", "a.ztd", "a", "a.txt"] {
            let zipped = [&b"PK\x03\x04"[..], &noise].concat();
            assert_ne!(judge(name, &noise, ROOM).verdict, Verdict::Files);
            assert_ne!(judge(name, &zipped, ROOM).verdict, Verdict::Files);
        }
    }
}
