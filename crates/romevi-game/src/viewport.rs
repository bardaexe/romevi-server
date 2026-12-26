// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The camera the game draws its picture with, from the game's own viewport records: the one its
//! `GET_SCREEN_COORD_FROM_WORLD_COORD` projects with and its upscaler is told of, so nothing has
//! to be guessed about units or the field of view.
//!
//! The game keeps [`RECORDS`] records in turn and two indices into them: one for the threads
//! that prepare a frame, one for those that draw it ([`DRAWN`]). Read in the game's code (the
//! native's function at `+0x29E3070`) and checked against a memory dump of the running game.

use crate::image::Image;

/// The viewport records, and the size and count of them.
const TABLE: u64 = 0xA94_BBB0;
const RECORD: u64 = 0x730;
const RECORDS: u32 = 4;
/// The index of the record the drawing threads use.
const DRAWN: u64 = 0xA21_0D14;

/// In a record: the projection and the camera's place in the world, each four rows of four
/// numbers (the camera's rows: right, up, back, position).
const PROJECTION: usize = 0x80;
const CAMERA: usize = 0xC0;
/// The near and the far distance, in metres.
const DISTANCES: usize = 0x6D0;
/// The size the game draws the world at, before its upscaler: width and height, as numbers with
/// a fraction.
const SIZE: usize = 0x720;

/// How far the camera's axes may be from a metre long and square to each other.
const AXES_TOLERANCE: f32 = 0.01;
/// The largest side of a picture that is believed.
const MOST_SIDE: u32 = 16_384;

/// The camera of one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub position: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
    /// How many metres to the side, and up, the edge of the picture is a metre ahead.
    pub half: [f32; 2],
    /// How far the frame's picture is moved for the upscaler, in halves of its width and height,
    /// to the right and up.
    pub jitter: [f32; 2],
    /// The near and the far distance, in metres.
    pub near: f32,
    pub far: f32,
    /// The size the world is drawn at, in pixels.
    pub size: [u32; 2],
}

/// The camera of the frame being drawn; none when the records do not read as a camera.
pub fn drawn(image: &Image) -> Option<Eye> {
    let index = image.read_u32(image.at(DRAWN))?;
    if index >= RECORDS {
        return None;
    }
    let record = image.read::<{ RECORD as usize }>(image.at(TABLE + u64::from(index) * RECORD))?;
    parse(&record)
}

/// The camera a record holds.
fn parse(record: &[u8; RECORD as usize]) -> Option<Eye> {
    let word = |at: usize| -> [u8; 4] { std::array::from_fn(|byte| record[at + byte]) };
    let number = |at: usize| f32::from_le_bytes(word(at));
    let row = |table: usize, row: usize| -> [f32; 3] {
        std::array::from_fn(|column| number(table + row * 16 + column * 4))
    };
    let [right, up, back, position] = std::array::from_fn(|at| row(CAMERA, at));
    let across = number(PROJECTION);
    let high = number(PROJECTION + 20);
    // The third row is multiplied by the distance behind the camera: a shift there is one of
    // the whole picture, the other way.
    let shift = row(PROJECTION, 2);
    let eye = Eye {
        position,
        right,
        up,
        forward: back.map(|part| -part),
        half: [1.0 / across, 1.0 / high],
        jitter: [-shift[0], -shift[1]],
        near: number(DISTANCES),
        far: number(DISTANCES + 4),
        // What is no size at all becomes 0, which `sound` refuses.
        size: [SIZE, SIZE + 4].map(|at| number(at) as u32),
    };
    eye.sound().then_some(eye)
}

impl Eye {
    /// Whether it reads as a camera at all.
    fn sound(&self) -> bool {
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let near = |value: f32, wanted: f32| (value - wanted).abs() < AXES_TOLERANCE;
        let axes = [self.right, self.up, self.forward];
        axes.iter().all(|axis| near(dot(*axis, *axis), 1.0))
            && near(dot(self.right, self.up), 0.0)
            && near(dot(self.up, self.forward), 0.0)
            && near(dot(self.forward, self.right), 0.0)
            && self.position.iter().all(|part| part.is_finite())
            && self.half.iter().all(|half| half.is_finite() && *half > 0.0)
            && self.jitter.iter().all(|shift| shift.abs() < 1.0)
            && self.near > 0.0
            && self.far > self.near
            && self.far.is_finite()
            && self.size.iter().all(|side| (1..=MOST_SIDE).contains(side))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record as the running game held it (its camera, projection, distances and size).
    fn record() -> [u8; RECORD as usize] {
        let mut record = [0u8; RECORD as usize];
        let mut put = |at: usize, numbers: &[f32]| {
            for (index, number) in numbers.iter().enumerate() {
                record[at + index * 4..][..4].copy_from_slice(&number.to_le_bytes());
            }
        };
        put(
            PROJECTION,
            &[1.21875, 0.0, 0.0, 0.0, 0.0, 2.166_67, 0.0, 0.0],
        );
        put(
            PROJECTION + 32,
            &[-0.000_735_522, -0.001_164, -1.000_01, -1.0],
        );
        put(PROJECTION + 48, &[0.0, 0.0, -0.050_000_3, 0.0]);
        put(CAMERA, &[0.999_872, 0.015_994_1, 0.0, 0.0]);
        put(CAMERA + 16, &[-0.001_185_27, 0.074_095_9, 0.997_25, 0.0]);
        put(CAMERA + 32, &[0.015_950_2, -0.997_123, 0.074_105_4, 0.0]);
        put(CAMERA + 48, &[-2778.09, -2914.89, 12.8291, 1.0]);
        put(DISTANCES, &[0.05, 10_000.0]);
        put(SIZE, &[1280.0, 720.0]);
        record
    }

    #[test]
    fn a_record_of_the_running_game_reads_as_its_camera() {
        let eye = parse(&record()).expect("a camera");
        assert_eq!(eye.position, [-2778.09, -2914.89, 12.8291]);
        assert_eq!(eye.size, [1280, 720]);
        assert_eq!((eye.near, eye.far), (0.05, 10_000.0));
        // It looks north and a little down, in a picture 16 by 9.
        assert!(eye.forward[1] > 0.99 && eye.forward[2] < 0.0);
        assert!((eye.half[0] / eye.half[1] - 16.0 / 9.0).abs() < 1e-3);
        assert_eq!(eye.jitter, [0.000_735_522, 0.001_164]);
    }

    #[test]
    fn what_does_not_read_as_a_camera_is_none() {
        assert_eq!(parse(&[0; RECORD as usize]), None);
        let mut bent = record();
        bent[CAMERA..][..4].copy_from_slice(&0.5f32.to_le_bytes());
        assert_eq!(parse(&bent), None);
        let mut endless = record();
        endless[DISTANCES + 4..][..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(parse(&endless), None);
    }
}
