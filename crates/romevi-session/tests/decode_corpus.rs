// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every reader of what a game sends, given what no game sends: each pinned example cut at every
//! byte, with every byte at its extremes, and noise. A reader refuses or reads; it never panics,
//! and it never keeps more than the bytes it was given can hold.
use romevi_session::body_pose::{BodyPose, lane::read_up};
use romevi_session::datagram;
use romevi_session::packet::{MAX_PACKET, ToServer, lines};
use romevi_session::state::{Packed, Sync};
use romevi_session::{Transform, parse_answer, parse_snapshot};

/// The wire as it is pinned: `name<tab>text or hexadecimal bytes`, a line each.
const WIRE: &str = include_str!("../../../docs/design/refactor/pins/wire.txt");
/// The bytes a length, a count or a tag is tried with.
const EXTREMES: [u8; 6] = [0x00, 0x01, 0x7F, 0x80, 0xFE, 0xFF];
/// The pieces of noise tried, and the longest.
const NOISES: usize = 20_000;
const LONGEST_NOISE: usize = 1_200;

/// The pinned examples whose names start with `prefix`.
fn pinned(prefix: &str) -> Vec<&'static str> {
    let found: Vec<&str> = WIRE
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(name, _)| name.starts_with(prefix))
        .map(|(_, value)| value.trim_end())
        .collect();
    assert!(!found.is_empty(), "{prefix}: nothing is pinned");
    found
}

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len() / 2)
        .map(|at| u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).unwrap())
        .collect()
}

/// `example` cut at every byte, one byte longer, and with each byte at every extreme.
fn spoiled(example: &[u8]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = (0..example.len())
        .map(|end| example[..end].to_vec())
        .collect();
    out.push([example, &[0xFF]].concat());
    for at in 0..example.len() {
        for extreme in EXTREMES {
            let mut changed = example.to_vec();
            changed[at] = extreme;
            out.push(changed);
        }
    }
    out
}

/// Noise that is the same every time: a small generator with a fixed start (xorshift64).
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// Up to [`LONGEST_NOISE`] bytes, the first of them `tag`.
    fn bytes(&mut self, tag: u8) -> Vec<u8> {
        let length = self.next() as usize % LONGEST_NOISE;
        let mut out = vec![tag];
        out.extend((0..length).map(|_| self.next() as u8));
        out
    }
}

fn read_sync(bytes: &[u8]) {
    let baseline = Packed::pack(Transform::new([1.0, 2.0, 3.0], 0.5).unwrap());
    if let Ok(sync) = Sync::decode(bytes, |_| Some(baseline)) {
        // An entity report is at least its id, its generation and a body.
        assert!(sync.reports.len() * 3 <= bytes.len());
    }
}

fn read_datagram(bytes: &[u8]) {
    let Ok(packet) = datagram::decode(bytes) else {
        return;
    };
    assert!(packet.payload.len() <= bytes.len());
    let _ = datagram::voice::spoken(&packet);
    if let Some((_, pose)) = read_up(&packet) {
        let _ = BodyPose::decode(pose);
    }
}

#[test]
fn a_packet_cut_short_changed_or_made_up_is_refused_or_read() {
    for example in pinned("packet.to_server.") {
        assert!(ToServer::decode(example.as_bytes()).is_ok(), "{example}");
        for packet in spoiled(example.as_bytes()) {
            let _ = ToServer::decode(&packet);
        }
        for end in 0..example.len() {
            let cut = ToServer::decode(&example.as_bytes()[..end]);
            assert!(cut.is_err(), "{}", &example[..end]);
        }
    }
    let mut noise = Noise(0x5EED);
    for _ in 0..NOISES {
        let bytes = noise.bytes(b'{');
        for line in lines(&bytes) {
            let _ = ToServer::decode(line);
        }
    }
}

#[test]
fn a_packet_nested_or_numbered_past_reason_is_refused() {
    let nested = |depth: usize| {
        let (open, close) = ("[".repeat(depth), "]".repeat(depth));
        format!(r#"{{"t":"fn.report","task":1,"data":{open}{close}}}"#)
    };
    assert!(ToServer::decode(nested(20).as_bytes()).is_ok());
    let deep = nested(MAX_PACKET / 2 - 100);
    assert!(ToServer::decode(deep.as_bytes()).is_err());
    for wrong in [
        r#"{"t":"entity.lost","entity":-1}"#,
        r#"{"t":"entity.lost","entity":4294967296}"#,
        r#"{"t":"entity.lost","entity":1.5}"#,
        r#"{"t":"blast.fire","at":[1e999,0,0]}"#,
        r#"{"t":"blast.fire","at":[1,2]}"#,
        r#"{"t":"blast.fire","at":[1,2,3,4]}"#,
        r#"{"t":"no.such.packet"}"#,
        r#"{}"#,
        "null",
    ] {
        assert!(ToServer::decode(wrong.as_bytes()).is_err(), "{wrong}");
    }
}

#[test]
fn a_sync_cut_short_changed_or_made_up_is_refused_or_read() {
    for example in pinned("state.sync.") {
        let example = bytes(example);
        let tag = example[0];
        for sync in spoiled(&example) {
            read_sync(&sync);
        }
        let mut noise = Noise(0x5EED + u64::from(tag));
        for _ in 0..NOISES {
            read_sync(&noise.bytes(tag));
        }
        // A true beginning, then noise: the counts and flags after it are made up.
        for _ in 0..NOISES {
            let end = noise.next() as usize % example.len();
            let made_up = noise.bytes(0);
            read_sync(&[&example[..end], &made_up].concat());
        }
    }
}

#[test]
fn a_datagram_cut_short_changed_or_made_up_is_refused_or_read() {
    let examples = [pinned("datagram."), pinned("body_pose.")].concat();
    for example in examples {
        let example = bytes(example);
        for changed in spoiled(&example) {
            read_datagram(&changed);
        }
        let mut noise = Noise(0x5EED + u64::from(example[0]));
        for _ in 0..NOISES {
            // The header of a true one, so what is behind it is looked at.
            let made_up = noise.bytes(0);
            read_datagram(&[&example[..datagram::HEADER], &made_up].concat());
        }
    }
}

#[test]
fn a_control_line_cut_short_or_made_up_is_refused_or_read() {
    let state = pinned("control.state")[0];
    for line in spoiled(state.as_bytes()) {
        if let Ok(line) = String::from_utf8(line) {
            let _ = parse_snapshot(&line);
            let _ = parse_answer(&line);
        }
    }
    let mut noise = Noise(0x5EED);
    for _ in 0..NOISES {
        let line = String::from_utf8_lossy(&noise.bytes(b'S')).into_owned();
        let _ = parse_snapshot(&line);
        let _ = parse_answer(&line);
    }
}
