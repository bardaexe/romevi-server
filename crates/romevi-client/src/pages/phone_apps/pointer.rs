// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The mouse on the phone's screen: which pixel of the page the cursor points at.
//!
//! The game holds the phone at the same place of its picture, tilted a little, whatever the player
//! does ([`CORNERS`], measured in the game's picture); the place is the same share of the picture's
//! height at every size and shape of the window.

use romevi_session::nui::dui::PHONE_SCREEN;

/// The corners of the phone's screen in the game's picture: how far right of its middle and below
/// its top, in the picture's heights. The top left one, then clockwise. Measured in a picture of
/// 960 by 540 pixels.
const CORNERS: [(f32, f32); 4] = [
    (-0.0500, 0.2093),
    (0.2778, 0.2278),
    (0.1944, 0.8556),
    (-0.1444, 0.8093),
];
/// This far beside the screen (of its width and height) the mouse is still on its edge: the phone
/// sways a little in the hand.
const BESIDE: f32 = 0.04;

/// The place of `point` on the quad of `corners`, as shares of its width and height: the inverse of
/// the projection of the unit square onto it.
fn place(corners: &[(f32, f32); 4], point: (f32, f32)) -> Option<(f32, f32)> {
    let [top_left, top_right, bottom_right, bottom_left] = *corners;
    let right = (top_right.0 - bottom_right.0, top_right.1 - bottom_right.1);
    let bottom = (
        bottom_left.0 - bottom_right.0,
        bottom_left.1 - bottom_right.1,
    );
    let rest = (
        top_left.0 - top_right.0 + bottom_right.0 - bottom_left.0,
        top_left.1 - top_right.1 + bottom_right.1 - bottom_left.1,
    );
    let area = right.0 * bottom.1 - bottom.0 * right.1;
    if area == 0.0 {
        return None;
    }
    // The projection's matrix, a row a line; its last number is 1.
    let far_x = (rest.0 * bottom.1 - bottom.0 * rest.1) / area;
    let far_y = (right.0 * rest.1 - rest.0 * right.1) / area;
    let (xx, xy, x0) = (
        top_right.0 - top_left.0 + far_x * top_right.0,
        bottom_left.0 - top_left.0 + far_y * bottom_left.0,
        top_left.0,
    );
    let (yx, yy, y0) = (
        top_right.1 - top_left.1 + far_x * top_right.1,
        bottom_left.1 - top_left.1 + far_y * bottom_left.1,
        top_left.1,
    );
    let (x, y) = point;
    let across = (yy - y0 * far_y) * x + (x0 * far_y - xy) * y + (xy * y0 - x0 * yy);
    let down = (y0 * far_x - yx) * x + (xx - x0 * far_x) * y + (x0 * yx - xx * y0);
    let depth = (yx * far_y - yy * far_x) * x + (xy * far_x - xx * far_y) * y + (xx * yy - xy * yx);
    (depth != 0.0).then(|| (across / depth, down / depth))
}

/// The pixel of the phone's page under the mouse at `mouse` of a picture of `size` pixels; none
/// beside the screen. `dragged`: a button is held that went down on it, and it stays on it.
pub(crate) fn pointed(mouse: (f32, f32), size: (f32, f32), dragged: bool) -> Option<(f32, f32)> {
    let (width, height) = size;
    // The middle of the pixel the mouse is on.
    let point = (
        (mouse.0 + 0.5 - width / 2.0) / height,
        (mouse.1 + 0.5) / height,
    );
    let (across, down) = place(&CORNERS, point)?;
    let on = |share: f32| (-BESIDE..=1.0 + BESIDE).contains(&share);
    if !dragged && !(on(across) && on(down)) {
        return None;
    }
    // The last pixel is one before the size.
    let pixel = |share: f32, size: u32| (share * size as f32).clamp(0.0, size as f32 - 1.0);
    Some((pixel(across, PHONE_SCREEN.0), pixel(down, PHONE_SCREEN.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: (f32, f32) = (960.0, 540.0);

    #[test]
    fn each_corner_of_the_screen_is_a_corner_of_the_page() {
        let shares = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        for (corner, share) in CORNERS.into_iter().zip(shares) {
            let (across, down) = place(&CORNERS, corner).unwrap();
            assert!((across - share.0).abs() < 0.001 && (down - share.1).abs() < 0.001);
        }
    }

    #[test]
    fn beside_the_phone_the_mouse_is_on_nothing_unless_it_drags() {
        let far_left = (100.0, 270.0);
        assert_eq!(pointed(far_left, SMALL, false), None);
        assert_eq!(pointed(far_left, SMALL, true).unwrap().0, 0.0);
        assert!(pointed((520.0, 280.0), SMALL, false).is_some());
    }

    #[test]
    fn the_place_is_the_same_in_a_larger_and_a_wider_picture() {
        let one = pointed((520.0, 280.0), SMALL, false).unwrap();
        // Twice as large, and half as wide again.
        let other = pointed((520.0 * 2.0 + 480.0, 560.0), (2880.0, 1080.0), false).unwrap();
        assert!((one.0 - other.0).abs() < 2.0 && (one.1 - other.1).abs() < 2.0);
    }
}
