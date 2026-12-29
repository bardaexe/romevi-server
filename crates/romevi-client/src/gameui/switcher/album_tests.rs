// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::Duration;

use super::*;

const CLOTHES: [u8; 32] = [7; 32];
const STUDIO: [u32; 2] = [1, 2];
const SIDE: u32 = 64;

/// A folder of a test's own, gone at its end.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let name = format!("romevi-album-{}-{test}", std::process::id());
        let folder = Self(std::env::temp_dir().join(name));
        let _ = fs::remove_dir_all(&folder.0);
        folder
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn look(model: u64) -> Look {
    Look::new(model, vec![1, 2])
}

fn place(server: &str, model: u64) -> Place {
    Place::new(server, &CLOTHES, &STUDIO, &look(model))
}

fn portrait(colour: u8) -> Portrait {
    let pixels = [colour, 3, 5, u8::MAX].repeat((SIDE * SIDE) as usize);
    Portrait::checked(SIDE, SIDE, pixels).unwrap()
}

#[test]
fn a_portrait_kept_is_found_again_and_only_on_its_own_server() {
    let folder = Folder::new("kept");
    let here = place("one", 5);
    keep(&folder.0, &here, &portrait(9)).unwrap();
    assert_eq!(find(&folder.0, &here), Some(portrait(9)));
    assert_eq!(find(&folder.0, &place("two", 5)), None);
    assert_eq!(find(&folder.0, &place("one", 6)), None);
    let there: Vec<Kept> = files(&folder.0.join(&here.server));
    assert_eq!(there.len(), 1, "nothing half written is left");
}

#[test]
fn everything_that_makes_a_portrait_is_in_its_name() {
    let base = place("one", 5);
    let mut dressed = look(5);
    dressed.pieces.push(3);
    let coloured = Look::with_variants(5, vec![1, 2], vec![(1, 9)]);
    let others = [
        Place::new("one", &CLOTHES, &STUDIO, &dressed),
        Place::new("one", &CLOTHES, &STUDIO, &coloured),
        Place::new("one", &CLOTHES, &STUDIO, &look(5).with_height(162)),
        Place::new("one", &CLOTHES, &[1, 3], &look(5)),
        Place::new("one", &[8; 32], &STUDIO, &look(5)),
        place("one", 6),
    ];
    for (at, other) in others.iter().enumerate() {
        assert_eq!(other.server, base.server);
        assert_ne!(other.picture, base.picture, "{at}");
        assert!(!others[..at].contains(other), "{at}");
    }
    assert_eq!(place("two", 5).picture, base.picture);
    assert_ne!(place("two", 5).server, base.server);
}

#[test]
fn a_file_that_is_no_portrait_is_not_used_and_goes() {
    let folder = Folder::new("untrusted");
    let here = place("one", 5);
    let path = here.file(&folder.0);
    keep(&folder.0, &here, &portrait(9)).unwrap();
    let good = fs::read(&path).unwrap();
    // A picture of nobody, one larger than a portrait, half a file, none at all, and a huge one.
    let picture = |side: u32, alpha: u8| {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, side, side);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        let pixels = [1, 1, 1, alpha].repeat((side * side) as usize);
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
        bytes
    };
    let bad = [
        picture(SIDE, 0),
        picture(300, u8::MAX),
        good[..good.len() / 2].to_vec(),
        Vec::new(),
        vec![0; MOST_OF_PICTURE as usize + 1],
    ];
    for (at, bytes) in bad.iter().enumerate() {
        fs::write(&path, bytes).unwrap();
        assert_eq!(find(&folder.0, &here), None, "{at}");
        assert!(!path.exists(), "{at}");
    }
    // Something else of that name is left alone.
    fs::create_dir_all(&path).unwrap();
    assert_eq!(find(&folder.0, &here), None);
    assert!(path.is_dir());
}

#[test]
fn what_was_used_longest_ago_goes_first() {
    let folder = Folder::new("limits");
    let used = |place: &Place, seconds: u64| {
        let file = fs::File::options()
            .write(true)
            .open(place.file(&folder.0))
            .unwrap();
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        file.set_modified(at).unwrap();
    };
    let places = [
        place("one", 1),
        place("one", 2),
        place("one", 3),
        place("two", 1),
    ];
    for (place, seconds) in places.iter().zip([30, 10, 20, 5]) {
        keep(&folder.0, place, &portrait(9)).unwrap();
        used(place, seconds);
    }
    let there = || {
        places
            .each_ref()
            .map(|place| place.file(&folder.0).exists())
    };
    let one = fs::metadata(places[0].file(&folder.0)).unwrap().len();
    let limits = |of_server, pictures| Limits {
        of_server,
        bytes: one * pictures,
    };
    trim(&folder.0, limits(2, 10));
    assert_eq!(there(), [true, false, true, true], "one server's own");
    // Found is used.
    assert!(find(&folder.0, &places[3]).is_some());
    trim(&folder.0, limits(2, 2));
    assert_eq!(there(), [true, false, false, true], "all together");
    trim(&folder.0, limits(2, 1));
    trim(&folder.0, limits(2, 1));
    assert_eq!(there(), [false, false, false, true]);
    assert_eq!(
        fs::read_dir(&folder.0).unwrap().count(),
        1,
        "no empty folder"
    );
}

#[test]
fn the_thread_answers_every_question_and_a_broken_disk_only_finds_nothing() {
    let folder = Folder::new("thread");
    let answer = |album: &Album| {
        let wait = Duration::from_secs(60);
        album.found.recv_timeout(wait).unwrap()
    };
    let album = Album::open(Some(folder.0.clone()));
    album.keep(place("one", 5), portrait(9));
    assert!(album.find(place("one", 5)));
    assert_eq!(answer(&album), (place("one", 5), Some(portrait(9))));
    // A file stands where the folder should be.
    let blocked = folder.0.join("blocked");
    fs::write(&blocked, "no folder").unwrap();
    let album = Album::open(Some(blocked));
    album.keep(place("one", 5), portrait(9));
    assert!(album.find(place("one", 5)));
    assert_eq!(answer(&album), (place("one", 5), None));
    assert!(!Album::open(None).find(place("one", 5)));
}
