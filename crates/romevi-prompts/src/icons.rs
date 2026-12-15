// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The title's icon movie: which icon pictures which pad controls, how the movie is recognised
//! and read, and how an icon is drawn anew as a key cap with a label.
//!
//! Ported from VODKA (by skuza, a fork of larp), `crates/larp-game/src/prompts.rs`,
//! GPL-3.0-or-later, as ROME VI (`crates/romevi-client/NOTICE.md`). Changed here: labels come
//! from the caller for each icon, and a single icon can be drawn as any key ([`key_cap_shapes`]).

use std::collections::{HashMap, HashSet};

use crate::formats::gfx::{
    self, Change, Contour, Depth, Edge, Movie, Placement, Point, ShapeBody, Sprite,
};
use crate::pad::PadControl;

/// The icon numbers and the gamepad controls each one pictures: the
/// numbers in the class names of the icon movie's sprites (Series 1.0.2.1),
/// matched to the pictures the title's own icons show.
pub const ICONS: &[(u32, &[PadControl])] = {
    use PadControl as C;
    const LEFT: &[PadControl] = &[
        C::LeftStickUp,
        C::LeftStickLeft,
        C::LeftStickDown,
        C::LeftStickRight,
    ];
    const RIGHT: &[PadControl] = &[
        C::RightStickUp,
        C::RightStickLeft,
        C::RightStickDown,
        C::RightStickRight,
    ];
    const PAD: &[PadControl] = &[C::Up, C::Down, C::Left, C::Right];
    &[
        (4, &[C::Up]),
        (5, &[C::Down]),
        (6, &[C::Left]),
        (7, &[C::Right]),
        (8, PAD),
        (9, PAD),
        (10, &[C::Up, C::Down]),
        (11, &[C::Left, C::Right]),
        (12, &[C::LeftStickUp]),
        (13, &[C::LeftStickDown]),
        (14, &[C::LeftStickLeft]),
        (15, &[C::LeftStickRight]),
        (16, &[C::LeftStick]),
        (17, LEFT),
        (18, &[C::LeftStickUp, C::LeftStickDown]),
        (19, &[C::LeftStickLeft, C::LeftStickRight]),
        (20, LEFT),
        (21, &[C::RightStickUp]),
        (22, &[C::RightStickDown]),
        (23, &[C::RightStickLeft]),
        (24, &[C::RightStickRight]),
        (25, &[C::RightStick]),
        (26, RIGHT),
        (27, &[C::RightStickUp, C::RightStickDown]),
        (28, &[C::RightStickLeft, C::RightStickRight]),
        (29, RIGHT),
        (30, &[C::A]),
        (31, &[C::B]),
        (32, &[C::X]),
        (33, &[C::Y]),
        (34, &[C::LeftShoulder]),
        (35, &[C::LeftTrigger]),
        (36, &[C::RightShoulder]),
        (37, &[C::RightTrigger]),
        (38, &[C::Menu]),
        (39, &[C::View]),
        (58, LEFT),
        (59, RIGHT),
    ]
};

/// A movie with fewer icons than this is not the icon movie.
const FEWEST_ICONS: usize = 20;
/// Controls whose icons the icon movie has besides.
const FACE_BUTTONS: [PadControl; 4] = [PadControl::A, PadControl::B, PadControl::X, PadControl::Y];

/// One icon cell: 64 pixels of 20 twips, the size of the title's own icon
/// pictures (Series 1.0.2.1).
pub const CELL_TWIPS: i32 = 1280;
/// The cap's distance from the cell's edge and its corner radius.
const CAP_MARGIN_TWIPS: i32 = 50;
const CAP_RADIUS_TWIPS: i32 = 220;
/// The label's distance from the cell's edge.
const LABEL_MARGIN_TWIPS: i32 = 250;
/// The tallest a row of a label is drawn: half the cell, so that a letter
/// and a sign of one key are drawn the same height.
const TALLEST_ROW_TWIPS: f64 = 640.0;
/// The distance between a label's two rows, in ems.
const ROW_EMS: f64 = 1.05;

const WHITE: [u8; 4] = [0xFF; 4];
const BLACK: [u8; 4] = [0, 0, 0, 0xFF];

/// A position in ems, x right; y up from the baseline in a glyph, down from
/// the first row's baseline once placed in a label.
pub type EmPoint = [f64; 2];

/// A character's outline, outer contours clockwise, and how far the pen
/// moves after it.
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub contours: Vec<Contour<EmPoint>>,
    pub advance_ems: f64,
}

/// The key cap: a rounded square, clockwise.
pub fn cap() -> Contour {
    let (low, high) = (CAP_MARGIN_TWIPS, CELL_TWIPS - CAP_MARGIN_TWIPS);
    let (near, far) = (low + CAP_RADIUS_TWIPS, high - CAP_RADIUS_TWIPS);
    let point = |x, y| Point { x, y };
    let corner = |cx, cy, x, y| Edge::Curve {
        control: point(cx, cy),
        to: point(x, y),
    };
    Contour {
        start: point(near, low),
        edges: vec![
            Edge::Line(point(far, low)),
            corner(high, low, high, near),
            Edge::Line(point(high, far)),
            corner(high, high, far, high),
            Edge::Line(point(near, high)),
            corner(low, high, low, far),
            Edge::Line(point(low, near)),
            corner(low, low, near, low),
        ],
    }
}

/// The labels of `keys` placed in the cell, from `glyphs`: in one row, or
/// in two rows of two keys for four. `None` when a character has no glyph.
pub fn label(keys: &[&str], glyphs: &HashMap<char, Glyph>) -> Option<Vec<Contour>> {
    let rows: Vec<String> = if keys.len() == 4 {
        keys.chunks(2).map(<[&str]>::concat).collect()
    } else {
        vec![keys.concat()]
    };
    // Each row's contours, x from the row's start, y down from the first
    // row's baseline.
    let mut placed: Vec<Vec<Contour<EmPoint>>> = Vec::new();
    let mut down = 0.0;
    for row in rows {
        let mut contours = Vec::new();
        let mut pen = 0.0;
        for character in row.chars() {
            let glyph = glyphs.get(&character)?;
            let place = |[x, y]: EmPoint| [x + pen, down - y];
            contours.extend(glyph.contours.iter().map(|contour| contour.map(place)));
            pen += glyph.advance_ems;
        }
        placed.push(contours);
        down += ROW_EMS;
    }
    let extent = |contours: &[Contour<EmPoint>], axis: usize| {
        contours
            .iter()
            .flat_map(Contour::points)
            .fold((f64::MAX, f64::MIN), |(low, high), point| {
                (low.min(point[axis]), high.max(point[axis]))
            })
    };
    let widths: Vec<(f64, f64)> = placed.iter().map(|row| extent(row, 0)).collect();
    let heights: Vec<(f64, f64)> = placed.iter().map(|row| extent(row, 1)).collect();
    let widest = widths
        .iter()
        .map(|(low, high)| high - low)
        .fold(0.0, f64::max);
    let tallest_row = heights
        .iter()
        .map(|(low, high)| high - low)
        .fold(0.0, f64::max);
    let (top, bottom) = heights
        .iter()
        .fold((f64::MAX, f64::MIN), |(low, high), &(a, b)| {
            (low.min(a), high.max(b))
        });
    if !(widest > 0.0 && tallest_row > 0.0) {
        return None;
    }
    let room = f64::from(CELL_TWIPS - 2 * LABEL_MARGIN_TWIPS);
    let scale = (room / widest)
        .min(room / (bottom - top))
        .min(TALLEST_ROW_TWIPS / tallest_row);
    let middle = f64::from(CELL_TWIPS) / 2.0;
    let mut contours = Vec::new();
    for (row, (low, high)) in placed.iter().zip(&widths) {
        // Inside the cell by construction, so the conversion keeps the value.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a position inside one icon cell"
        )]
        let twips = |[x, y]: EmPoint| Point {
            x: (middle + (x - (low + high) / 2.0) * scale).round() as i32,
            y: (middle + (y - (top + bottom) / 2.0) * scale).round() as i32,
        };
        contours.extend(row.iter().map(|contour| contour.map(twips)));
    }
    Some(contours)
}

/// The icon number a class name ends in, after its last `_`.
pub fn icon_number(name: &[u8]) -> Option<u32> {
    let digits = name.get(name.iter().rposition(|&byte| byte == b'_')? + 1..)?;
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// The shapes a sprite places, back to front, when it is one still frame of
/// placements; `None` when it changes over time or masks.
pub fn still_shapes(sprite: &Sprite) -> Option<Vec<u16>> {
    let mut placed: Vec<(Depth, u16)> = sprite
        .placements
        .iter()
        .map(|placement| match placement.change {
            Change::Place(character) if placement.frame == 0 => Some((placement.depth, character)),
            Change::Place(_)
            | Change::Mask(_)
            | Change::Replace(_)
            | Change::Modify
            | Change::Remove
            | Change::Unread => None,
        })
        .collect::<Option<_>>()?;
    placed.sort_unstable();
    if placed.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return None;
    }
    Some(placed.into_iter().map(|(_, shape)| shape).collect())
}

/// The controls an icon number pictures.
pub fn controls(number: u32) -> Option<&'static [PadControl]> {
    ICONS
        .iter()
        .find(|(known, _)| *known == number)
        .map(|(_, controls)| *controls)
}

/// How many times each character is placed, anywhere in a movie. `None`
/// when a placement does not say what it places.
fn uses(sprites: &[Sprite], timeline: &[Placement]) -> Option<HashMap<u16, u32>> {
    let mut uses = HashMap::new();
    let placements = sprites
        .iter()
        .flat_map(|sprite| &sprite.placements)
        .chain(timeline);
    for placement in placements {
        match placement.change {
            Change::Place(character) | Change::Mask(character) | Change::Replace(character) => {
                *uses.entry(character).or_insert(0) += 1;
            }
            Change::Modify | Change::Remove => {}
            Change::Unread => return None,
        }
    }
    Some(uses)
}

/// Why a movie was not redrawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It is not the icon movie.
    NotIconMovie,
    /// It is the icon movie, but it places something this module cannot read.
    Unreadable,
    /// It is the icon movie, but no icon of it could be drawn: a glyph is
    /// missing, or a shape is drawn elsewhere too.
    NothingDrawn,
}

/// The icon movie, read: the movie, and each icon that may be drawn anew,
/// as its number and its shapes back to front. An icon is left out when a
/// shape of it is drawn elsewhere too, or is not one shape this module
/// writes.
pub struct Icons<'a> {
    pub movie: Movie<'a>,
    pub icons: Vec<(u32, Vec<u16>)>,
}

/// Reads `movie` as the icon movie.
pub fn read_icons(movie: &[u8]) -> Result<Icons<'_>, Refusal> {
    let movie = Movie::parse(movie).ok_or(Refusal::NotIconMovie)?;
    // The class table first: it alone tells most movies apart. The first
    // class of each known number names that icon's sprite.
    let mut numbers = HashSet::new();
    let mut wanted: HashMap<u16, u32> = HashMap::new();
    for (sprite, name) in movie.classes().ok_or(Refusal::NotIconMovie)? {
        let Some(number) = icon_number(name).filter(|&n| controls(n).is_some()) else {
            continue;
        };
        if numbers.insert(number) {
            wanted.entry(sprite).or_insert(number);
        }
    }
    let has_icon = |button: PadControl| {
        ICONS
            .iter()
            .any(|&(number, controls)| controls == [button] && numbers.contains(&number))
    };
    if numbers.len() < FEWEST_ICONS || !FACE_BUTTONS.into_iter().all(has_icon) {
        return Err(Refusal::NotIconMovie);
    }
    if movie.defines_buttons() {
        return Err(Refusal::Unreadable);
    }
    let sprites = movie.sprites().ok_or(Refusal::Unreadable)?;
    let timeline = movie.timeline().ok_or(Refusal::Unreadable)?;
    let uses = uses(&sprites, &timeline).ok_or(Refusal::Unreadable)?;
    let mut icons: Vec<(u32, Vec<u16>)> = sprites
        .iter()
        .filter_map(|sprite| Some((wanted.remove(&sprite.id)?, still_shapes(sprite)?)))
        .collect();
    if icons.iter().filter(|(_, shapes)| shapes.len() >= 2).count() < FEWEST_ICONS {
        return Err(Refusal::NotIconMovie);
    }
    let definitions = movie.shape_counts();
    icons.retain(|(_, shapes)| {
        shapes
            .iter()
            .all(|shape| uses.get(shape) == Some(&1) && definitions.get(shape) == Some(&1))
    });
    Ok(Icons { movie, icons })
}

/// The start of the class name of each icon of the title's icon movie; the icon number follows.
pub const ICON_CLASS: &[u8] = b"platform_xbsx.input_icons.Main_Button_";

/// Whether `movie` is an icon movie by its class table alone: at least [`FEWEST_ICONS`] known
/// icon numbers among its classes, the four face buttons among them. The title's movie and a
/// runtime's redrawn copy of it both are.
#[must_use]
pub fn is_icon_movie(movie: &[u8]) -> bool {
    let Some(classes) = Movie::parse(movie).and_then(|movie| movie.classes()) else {
        return false;
    };
    let numbers: HashSet<u32> = classes
        .iter()
        .filter(|(_, name)| name.starts_with(ICON_CLASS))
        .filter_map(|(_, name)| icon_number(name))
        .filter(|&number| controls(number).is_some())
        .collect();
    let has_icon = |button: PadControl| {
        ICONS
            .iter()
            .any(|&(number, controls)| controls == [button] && numbers.contains(&number))
    };
    numbers.len() >= FEWEST_ICONS && FACE_BUTTONS.into_iter().all(has_icon)
}

/// The sprite of each icon number, as the movie's first class of the title's names it.
#[must_use]
pub fn icon_sprites(movie: &Movie) -> HashMap<u32, u16> {
    let mut sprites = HashMap::new();
    for (sprite, name) in movie.classes().unwrap_or_default() {
        if let Some(number) = name
            .strip_prefix(ICON_CLASS)
            .and_then(|_| icon_number(name))
        {
            sprites.entry(number).or_insert(sprite);
        }
    }
    sprites
}

/// The glyph of each character of `texts`, the font asked once for each.
pub fn glyphs_for<'a>(
    texts: impl IntoIterator<Item = &'a str>,
    glyph: &dyn Fn(char) -> Option<Glyph>,
) -> HashMap<char, Glyph> {
    let mut asked = HashSet::new();
    let mut glyphs = HashMap::new();
    for character in texts.into_iter().flat_map(str::chars) {
        if asked.insert(character)
            && let Some(found) = glyph(character)
        {
            glyphs.insert(character, found);
        }
    }
    glyphs
}

/// An icon's shapes (back to front) drawn as a key cap: the back one a white cap, the next one
/// `keys` in black, any further one nothing. `None` when a character has no glyph or the icon
/// has fewer than two shapes.
#[must_use]
pub fn key_cap_shapes(
    shapes: &[u16],
    keys: &[&str],
    glyphs: &HashMap<char, Glyph>,
) -> Option<Vec<ShapeBody>> {
    let [back, front, rest @ ..] = shapes else {
        return None;
    };
    let label = gfx::shape(*front, BLACK, &label(keys, glyphs)?)?;
    // Fill style 0, as the title's own shapes have it: with the cap's colour as style 1, the
    // first screen stayed black in one run.
    let mut bodies = vec![gfx::shape(*back, WHITE, &[cap()])?, label];
    for &shape in rest {
        bodies.push(gfx::shape(shape, BLACK, &[])?);
    }
    Some(bodies)
}

/// `movie` with each icon `labels` names keys for drawn as a key cap of those keys, lettered
/// with `glyph`; every other icon as it was.
pub fn draw_labels(
    movie: &[u8],
    glyph: &dyn Fn(char) -> Option<Glyph>,
    labels: &dyn Fn(u32) -> Option<Vec<String>>,
) -> Result<Vec<u8>, Refusal> {
    let Icons { movie, icons } = read_icons(movie)?;
    let wanted: Vec<(u32, Vec<String>)> = icons
        .iter()
        .filter_map(|&(number, _)| Some((number, labels(number)?)))
        .collect();
    let glyphs = glyphs_for(
        wanted
            .iter()
            .flat_map(|(_, keys)| keys.iter().map(String::as_str)),
        glyph,
    );
    let mut bodies: Vec<ShapeBody> = Vec::new();
    for (number, shapes) in &icons {
        let Some((_, keys)) = wanted.iter().find(|(wanted, _)| wanted == number) else {
            continue;
        };
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        if let Some(drawn) = key_cap_shapes(shapes, &keys, &glyphs) {
            bodies.extend(drawn);
        }
    }
    if bodies.is_empty() {
        return Err(Refusal::NothingDrawn);
    }
    movie.replace_shapes(&bodies).ok_or(Refusal::Unreadable)
}

/// The icon a key cap of any key is drawn into, and copied from: A's, else another face
/// button's, else the first icon of one control with two shapes or more.
#[must_use]
pub fn template(icons: &Icons) -> Option<(u32, Vec<u16>)> {
    let usable = |&&(number, ref shapes): &&(u32, Vec<u16>)| {
        shapes.len() >= 2 && controls(number).is_some_and(|controls| controls.len() == 1)
    };
    [30, 31, 32, 33]
        .iter()
        .find_map(|&wanted| {
            icons
                .icons
                .iter()
                .filter(usable)
                .find(|(number, _)| *number == wanted)
        })
        .or_else(|| icons.icons.iter().find(usable))
        .cloned()
}

/// Hand-built movies for the tests of this crate.
#[cfg(test)]
pub mod fixtures {
    use super::ICONS;

    pub const END: u16 = 0;
    pub const SHOW_FRAME: u16 = 1;
    pub const PLACE_OBJECT_2: u16 = 26;
    pub const DEFINE_SHAPE_3: u16 = 32;
    pub const DEFINE_SPRITE: u16 = 39;
    pub const PLACE_OBJECT_3: u16 = 70;
    pub const SYMBOL_CLASS: u16 = 76;

    /// The first sprite id the fixtures give.
    pub const FIRST_SPRITE: u16 = 60_000;

    pub fn tag(code: u16, body: &[u8]) -> Vec<u8> {
        let mut bytes = ((code << 6) | 0x3F).to_le_bytes().to_vec();
        bytes.extend(u32::try_from(body.len()).unwrap().to_le_bytes());
        bytes.extend(body);
        bytes
    }

    /// A placement of `shape` at `depth`, with a matrix.
    pub fn place(depth: u16, shape: u16) -> Vec<u8> {
        let mut body = vec![0b110];
        body.extend(depth.to_le_bytes());
        body.extend(shape.to_le_bytes());
        tag(PLACE_OBJECT_2, &body)
    }

    /// A placement of `shape` at `depth` as a mask over deeper ones.
    pub fn mask(depth: u16, shape: u16) -> Vec<u8> {
        let mut body = vec![0x46];
        body.extend(depth.to_le_bytes());
        body.extend(shape.to_le_bytes());
        tag(PLACE_OBJECT_2, &body)
    }

    /// The body a hand-built movie gives the shape `id`.
    pub fn picture(id: u16) -> Vec<u8> {
        [id.to_le_bytes(), [0xAB, 0xCD]].concat()
    }

    /// A movie of `shapes`, then sprites of their own tags, then a class
    /// table naming characters.
    pub fn movie(
        shapes: &[u16],
        sprites: &[(u16, Vec<Vec<u8>>)],
        classes: &[(u16, String)],
    ) -> Vec<u8> {
        let mut bytes = b"GFX\x0b\0\0\0\0\0\0\x1e\x01\0".to_vec();
        for &shape in shapes {
            bytes.extend(tag(DEFINE_SHAPE_3, &picture(shape)));
        }
        for (id, own) in sprites {
            let mut body = [id.to_le_bytes(), [0, 0]].concat();
            body.extend(own.concat());
            body.extend(tag(END, &[]));
            bytes.extend(tag(DEFINE_SPRITE, &body));
        }
        let mut table = u16::try_from(classes.len()).unwrap().to_le_bytes().to_vec();
        for (id, name) in classes {
            table.extend(id.to_le_bytes());
            table.extend(name.bytes());
            table.push(0);
        }
        bytes.extend(tag(SYMBOL_CLASS, &table));
        bytes.extend(tag(END, &[]));
        let len = u32::try_from(bytes.len()).unwrap().to_le_bytes();
        bytes[4..8].copy_from_slice(&len);
        bytes
    }

    /// Every known icon with three shapes of its own, placed back to
    /// front: 100 times its number, and the two after it.
    pub fn known_icons() -> Vec<(u32, Vec<u16>)> {
        ICONS
            .iter()
            .map(|&(number, _)| {
                let first = 100 * u16::try_from(number).unwrap();
                (number, vec![first, first + 1, first + 2])
            })
            .collect()
    }

    /// The parts of a movie, for a test to change before it is built.
    pub struct Parts {
        pub shapes: Vec<u16>,
        pub sprites: Vec<(u16, Vec<Vec<u8>>)>,
        pub classes: Vec<(u16, String)>,
    }

    impl Parts {
        pub fn movie(&self) -> Vec<u8> {
            movie(&self.shapes, &self.sprites, &self.classes)
        }
    }

    /// The parts of a movie of `icons`, each a sprite placing its shapes at
    /// depths 1, 2 and so on, with a class named for its number.
    pub fn parts(icons: &[(u32, Vec<u16>)]) -> Parts {
        let mut shapes: Vec<u16> = icons
            .iter()
            .flat_map(|(_, shapes)| shapes.clone())
            .collect();
        shapes.sort_unstable();
        shapes.dedup();
        let sprite = |index: usize| FIRST_SPRITE + u16::try_from(index).unwrap();
        let sprites = icons
            .iter()
            .enumerate()
            .map(|(index, (_, shapes))| {
                let placed = (1..).zip(shapes).map(|(depth, &shape)| place(depth, shape));
                (sprite(index), placed.collect())
            })
            .collect();
        let classes = icons
            .iter()
            .enumerate()
            .map(|(index, (number, _))| {
                (
                    sprite(index),
                    format!("platform_xbsx.input_icons.Main_Button_{number}"),
                )
            })
            .collect();
        Parts {
            shapes,
            sprites,
            classes,
        }
    }

    pub fn icon_movie(icons: &[(u32, Vec<u16>)]) -> Vec<u8> {
        parts(icons).movie()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::fixtures::{icon_movie, known_icons};
    use super::{
        Glyph, Refusal, draw_labels, icon_number, icon_sprites, is_icon_movie, key_cap_shapes,
        read_icons, template,
    };
    use crate::formats::gfx::{Contour, Edge, Movie};

    fn square(_: char) -> Option<Glyph> {
        Some(Glyph {
            contours: vec![Contour {
                start: [0.0, 0.0],
                edges: [[0.0, 0.5], [0.5, 0.5], [0.5, 0.0], [0.0, 0.0]]
                    .map(Edge::Line)
                    .to_vec(),
            }],
            advance_ems: 0.6,
        })
    }

    #[test]
    fn the_icon_movie_is_known_by_its_classes() {
        let movie = icon_movie(&known_icons());
        assert!(is_icon_movie(&movie));
        let few: Vec<_> = known_icons().into_iter().take(10).collect();
        assert!(!is_icon_movie(&icon_movie(&few)));
        assert!(!is_icon_movie(b"GFX\x0a"));
        assert_eq!(
            icon_number(b"platform_xbsx.input_icons.Main_Button_37"),
            Some(37)
        );
    }

    #[test]
    fn each_icon_has_its_sprite_and_a_face_button_is_the_template() {
        let bytes = icon_movie(&known_icons());
        let icons = read_icons(&bytes).unwrap();
        let sprites = icon_sprites(&Movie::parse(&bytes).unwrap());
        assert_eq!(sprites.len(), known_icons().len());
        let (number, shapes) = template(&icons).unwrap();
        assert_eq!((number, shapes), (30, vec![3000, 3001, 3002]));
    }

    #[test]
    fn a_key_cap_needs_two_shapes_and_every_glyph() {
        let glyphs: HashMap<char, Glyph> = [('E', square('E').unwrap())].into();
        let drawn = key_cap_shapes(&[1, 2, 3], &["E"], &glyphs).unwrap();
        assert_eq!(drawn.iter().map(|b| b.id()).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(key_cap_shapes(&[1], &["E"], &glyphs).is_none());
        assert!(key_cap_shapes(&[1, 2], &["Q"], &glyphs).is_none());
    }

    #[test]
    fn labels_are_drawn_where_asked_and_nothing_drawn_is_refused() {
        let bytes = icon_movie(&known_icons());
        let drawn = draw_labels(&bytes, &square, &|n| {
            (n == 30).then(|| vec!["E".to_owned()])
        });
        let drawn = drawn.unwrap();
        assert_ne!(drawn, bytes);
        assert!(Movie::parse(&drawn).is_some());
        assert_eq!(
            draw_labels(&bytes, &square, &|_| None).err(),
            Some(Refusal::NothingDrawn)
        );
    }
}
