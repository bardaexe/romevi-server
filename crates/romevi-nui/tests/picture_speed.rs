// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What handing a page's picture over costs: the host's look at its rows and the copy of what
//! changed, and the game's copy of that part. A report, never an assertion. Run it on a release
//! build:
//! `cargo test --release -p romevi-nui --test picture_speed -- --ignored --nocapture`.
#![cfg(windows)]

use romevi_nui::shm::Shared;
use std::time::{Duration, Instant};

/// How many pictures of each kind are handed over; the median is reported.
const PICTURES: usize = 60;
const PIXEL: usize = 4;
/// The side of the square that changes in the small case, in pixels.
const SQUARE: usize = 200;

fn median(mut times: Vec<Duration>) -> f64 {
    times.sort_unstable();
    times[times.len() / 2].as_secs_f64() * 1e3
}

/// Change `bgra`, a picture `width` wide, for picture `number`: nothing, a square, or all of it.
fn draw(what: &str, bgra: &mut [u8], width: usize, number: usize) {
    let shade = number as u8;
    match what {
        "nothing" => {}
        "a square" => {
            for row in bgra
                .chunks_exact_mut(width * PIXEL)
                .skip(SQUARE)
                .take(SQUARE)
            {
                row[SQUARE * PIXEL..2 * SQUARE * PIXEL].fill(shade);
            }
        }
        _ => bgra.fill(shade),
    }
}

#[test]
#[ignore = "a report to run by hand on a release build"]
fn picture_speed_report() {
    for (width, height) in [(1280, 720), (1920, 1080), (3840, 2160)] {
        for what in ["nothing", "a square", "all of it"] {
            let memory = Shared::create_sized(width, height).unwrap();
            let row = width as usize * PIXEL;
            let mut bgra = vec![255u8; row * height as usize];
            let mut upload = vec![0u8; bgra.len()];
            let (mut handing, mut taking) = (Vec::new(), Vec::new());
            let mut held = None;
            for number in 0..PICTURES {
                draw(what, &mut bgra, width as usize, number);
                let began = Instant::now();
                assert!(memory.write_rows(width, height, |y| &bgra[y * row..][..row]));
                handing.push(began.elapsed());
                let latest = memory.peek().unwrap();
                let began = Instant::now();
                let part = held.and_then(|held| memory.changed_since(held, latest));
                match part {
                    Some(part) if part.is_empty() => {}
                    Some(part) => {
                        assert!(memory.read_part(latest, part, &mut upload, row).is_some())
                    }
                    None => assert!(memory.read_rows(latest, &mut upload, row).is_some()),
                }
                taking.push(began.elapsed());
                held = Some(latest.sequence);
            }
            println!(
                "{width} x {height}, {what:<9} changes: {:>6.2} ms in the page program, \
                 {:>6.2} ms in the game",
                median(handing),
                median(taking)
            );
        }
    }
}
