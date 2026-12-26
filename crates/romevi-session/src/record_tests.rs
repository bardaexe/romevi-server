// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

// A part fits what a frame may be followed by, and the stream goes after the files stream.
const _: () = assert!(PART_MAX <= crate::MAX_DATA);
const _: () = assert!(PRIORITY < crate::files::PRIORITY);

/// An Ogg page with a body of `body` bytes, in segments of at most 255.
fn page(body: usize) -> Vec<u8> {
    let mut laces = vec![255u8; body / 255];
    laces.push((body % 255) as u8);
    let mut bytes = b"OggS".to_vec();
    bytes.resize(OGG_SEGMENTS_AT, 0);
    bytes.push(laces.len() as u8);
    bytes.extend_from_slice(&laces);
    bytes.extend(std::iter::repeat_n(7u8, body));
    bytes
}

#[test]
fn whole_ogg_pages_are_taken_and_a_cut_one_is_not() {
    let two = [page(10), page(600)].concat();
    assert!(ogg_pages(&page(0)));
    assert!(ogg_pages(&two));
    assert!(!ogg_pages(&two[..two.len() - 1]), "the last page cut");
    assert!(!ogg_pages(&[two.clone(), b"Ogg".to_vec()].concat()));
    assert!(!ogg_pages(&[]));
    let mut other = page(5);
    other[0] = b'X';
    assert!(!ogg_pages(&other));
    let mut version = page(5);
    version[OGG_VERSION_AT] = 1;
    assert!(!ogg_pages(&version));
}

#[test]
fn the_last_pages_granule_says_how_long_it_is() {
    let mut first = page(10);
    first[OGG_GRANULE_AT].copy_from_slice(&960u64.to_le_bytes());
    let mut second = page(20);
    second[OGG_GRANULE_AT].copy_from_slice(&48_000u64.to_le_bytes());
    let mut none = page(5);
    none[OGG_GRANULE_AT].copy_from_slice(&u64::MAX.to_le_bytes());
    let tail = [b"junk".to_vec(), first, second.clone(), none].concat();
    assert_eq!(ogg_last_granule(&tail), Some(48_000));
    // A page cut at the end of a tail read from a file counts for nothing.
    let cut = [second.clone(), second[..10].to_vec()].concat();
    assert_eq!(ogg_last_granule(&cut), Some(48_000));
    assert_eq!(ogg_last_granule(b"nothing"), None);
}

#[test]
fn a_part_head_is_read_within_the_limits() {
    assert_eq!(parse_part("PART 7 100").ok(), Some((7, 100)));
    assert!(parse_part(&format!("PART 7 {}", PART_MAX + 1)).is_err());
    assert!(parse_part("PART 7 0").is_err());
    assert!(parse_part("PART 7").is_err());
    assert!(parse_part("PART 7 1 2").is_err());
    assert!(parse_part("DATA 7 1").is_err());
}

#[test]
fn the_hello_names_this_protocol() {
    assert_eq!(is_hello(&format!("CAPTURE {VERSION}")).ok(), Some(true));
    assert_eq!(is_hello("FILES 1").ok(), Some(false));
    assert!(matches!(is_hello("CAPTURE 1"), Err(Error::Version)));
    assert!(matches!(
        is_hello(&format!("CAPTURE {VERSION} x")),
        Err(Error::BadFrame)
    ));
}

#[test]
fn an_order_and_its_end_go_by_their_words() {
    let ask = Ask::sample();
    let wire = serde_json::to_value(ask).unwrap();
    assert_eq!(wire["kind"], "screen");
    assert_eq!(serde_json::from_value::<Ask>(wire).unwrap(), ask);
    assert!(ask.fits());
    let voice = Ask {
        kind: Kind::Microphone,
        video: None,
        sound: false,
        ..ask
    };
    assert!(!voice.fits(), "no game records the microphone");
    for end in [
        End::Stopped,
        End::Player,
        End::Revoked,
        End::Hidden,
        End::Slow,
        End::Microphone,
        End::Failed,
    ] {
        let word = serde_json::to_value(end).unwrap();
        assert_eq!(word, end.word());
    }
}

#[test]
fn a_screen_recording_says_its_picture_and_only_it_does() {
    let screen = Ask {
        kind: Kind::Screen,
        video: Some(Video::default()),
        sound: false,
        ..Ask::sample()
    };
    let wire = serde_json::to_value(screen).unwrap();
    assert_eq!(wire["video"]["fps"], 15);
    assert_eq!(wire.get("sound"), None, "unsaid: without");
    assert_eq!(serde_json::from_value::<Ask>(wire).unwrap(), screen);
    assert!(screen.fits());
    let heard = Ask {
        sound: true,
        ..screen
    };
    assert!(heard.fits());
    let voice_with_sound = Ask {
        kind: Kind::Microphone,
        video: None,
        ..heard
    };
    assert!(!voice_with_sound.fits(), "a voice is the sound itself");
    let without = Ask {
        video: None,
        ..screen
    };
    assert!(!without.fits(), "a screen recording needs its picture");
    let too_wide = Ask {
        video: Some(Video {
            width: 4000,
            ..Video::default()
        }),
        ..screen
    };
    assert!(!too_wide.fits());
    let voice_with_picture = Ask {
        kind: Kind::Microphone,
        ..screen
    };
    assert!(!voice_with_picture.fits());
    assert!(
        serde_json::to_value(without)
            .unwrap()
            .get("video")
            .is_none()
    );
}
