// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The framework's copy of the icon movie, built once from the title's own, in memory:
//!
//! - `romevi_xbox.Main_Button_<N>`: the title's own icons again (a pad's pictures);
//! - `romevi_ps.Main_Button_<N>`: the PlayStation symbols ([`crate::playstation`]);
//! - `romevi_key.K<cap>`: one key cap per key with a label, and the mouse look caps
//!   ([`crate::labels`]), each drawn into a copy of one icon (A's) so that all look alike;
//! - `romevi_multi.Main_Button_<N>`: the icons of several controls (a stick's or the direction
//!   pad's directions) as key caps of the keys at the time of the build;
//! - `romevi_live.Icon<N>`: the live icons ([`crate::live`]).
//!
//! The title's own classes stay as they were. Which classes were made is in [`Exports`].

use crate::formats::abc::Abc;
use crate::formats::gfx::SpriteCopy;
use crate::icons::{
    Glyph, Refusal, controls, glyphs_for, icon_sprites, key_cap_shapes, read_icons, template,
};
use crate::labels::{self, CAPS, Cap};
use crate::live::{live_class, live_classes};
use crate::playstation::playstation;

pub const XBOX: &[u8] = b"romevi_xbox.Main_Button_";
pub const PLAYSTATION: &[u8] = b"romevi_ps.Main_Button_";
pub const MULTI: &[u8] = b"romevi_multi.Main_Button_";
pub const KEY: &[u8] = b"romevi_key.K";

/// `prefix` and `number`, a class name.
#[must_use]
pub fn class(prefix: &[u8], number: u32) -> Vec<u8> {
    [prefix, number.to_string().as_bytes()].concat()
}

/// Which classes a built movie exports, as bits: icon numbers below 64, caps below [`CAPS`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exports {
    pub xbox: u64,
    pub playstation: u64,
    pub multi: u64,
    pub live: u64,
    pub caps: [u64; CAPS.div_ceil(64)],
}

impl Exports {
    #[must_use]
    pub fn has_cap(&self, cap: Cap) -> bool {
        let cap = usize::from(cap);
        self.caps
            .get(cap / 64)
            .is_some_and(|bits| bits & (1 << (cap % 64)) != 0)
    }

    fn add_cap(&mut self, cap: Cap) {
        let cap = usize::from(cap);
        if let Some(bits) = self.caps.get_mut(cap / 64) {
            *bits |= 1 << (cap % 64);
        }
    }
}

/// A built movie and what it exports.
pub struct Built {
    pub movie: Vec<u8>,
    pub exports: Exports,
}

/// What a build needs besides the title's movie.
pub struct Inputs<'a> {
    /// A character's outline, from the host's fonts.
    pub glyph: &'a dyn Fn(char) -> Option<Glyph>,
    /// The character the player's keyboard prints on a punctuation key.
    pub printed: &'a dyn Fn(u8) -> Option<char>,
    /// What each multi-control icon reads (`crate::rules::group_labels`); `None` keeps the
    /// Xbox picture for it.
    pub group: &'a dyn Fn(u32) -> Option<Vec<String>>,
}

/// The framework's copy of `original`, the title's icon movie.
pub fn build(original: &[u8], inputs: &Inputs) -> Result<Built, Refusal> {
    let icons = read_icons(original)?;
    let sprites = icon_sprites(&icons.movie);
    let mut exports = Exports::default();
    let ps = playstation(original, inputs.glyph).ok();
    let ps_icons = ps.as_deref().and_then(|bytes| read_icons(bytes).ok());

    let mut copies: Vec<SpriteCopy> = Vec::new();
    for (number, _) in &icons.icons {
        let (Some(&sprite), true) = (sprites.get(number), *number < 64) else {
            continue;
        };
        copies.push(SpriteCopy {
            from: &icons.movie,
            sprite,
            class: class(XBOX, *number),
            shapes: Vec::new(),
        });
        exports.xbox |= 1 << number;
    }
    if let Some(ps_icons) = &ps_icons {
        let ps_sprites = icon_sprites(&ps_icons.movie);
        for (number, _) in &ps_icons.icons {
            let (Some(&sprite), true) = (ps_sprites.get(number), *number < 64) else {
                continue;
            };
            copies.push(SpriteCopy {
                from: &ps_icons.movie,
                sprite,
                class: class(PLAYSTATION, *number),
                shapes: Vec::new(),
            });
            exports.playstation |= 1 << number;
        }
    }

    // The icons of several controls, each lettered with its keys.
    let groups: Vec<(u32, Vec<String>)> = icons
        .icons
        .iter()
        .filter(|(number, _)| *number < 64 && controls(*number).is_some_and(|c| c.len() > 1))
        .filter_map(|(number, _)| Some((*number, (inputs.group)(*number)?)))
        .collect();
    let caps = labels::all_caps(inputs.printed);
    let glyphs = glyphs_for(
        caps.iter().map(|(_, label)| label.as_str()).chain(
            groups
                .iter()
                .flat_map(|(_, keys)| keys.iter().map(String::as_str)),
        ),
        inputs.glyph,
    );
    for (number, keys) in &groups {
        let Some((_, shapes)) = icons.icons.iter().find(|(n, _)| n == number) else {
            continue;
        };
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        let (Some(&sprite), Some(drawn)) =
            (sprites.get(number), key_cap_shapes(shapes, &keys, &glyphs))
        else {
            continue;
        };
        copies.push(SpriteCopy {
            from: &icons.movie,
            sprite,
            class: class(MULTI, *number),
            shapes: drawn,
        });
        exports.multi |= 1 << number;
    }

    // One cap for every key with a label, drawn into the template icon.
    if let Some((number, shapes)) = template(&icons)
        && let Some(&sprite) = sprites.get(&number)
    {
        for (cap, label) in &caps {
            let Some(drawn) = key_cap_shapes(&shapes, &[label.as_str()], &glyphs) else {
                continue;
            };
            copies.push(SpriteCopy {
                from: &icons.movie,
                sprite,
                class: class(KEY, u32::from(*cap)),
                shapes: drawn,
            });
            exports.add_cap(*cap);
        }
    }
    if exports.caps.iter().all(|&bits| bits == 0) {
        return Err(Refusal::NothingDrawn);
    }
    let mut abc = Abc::new();
    for copy in &copies {
        abc.sprite_asset(&copy.class).ok_or(Refusal::Unreadable)?;
    }
    let live: Vec<u32> = (0..64).filter(|n| exports.xbox & (1 << n) != 0).collect();
    live_classes(&mut abc, &live).ok_or(Refusal::Unreadable)?;
    exports.live = exports.xbox;
    let abc = abc.do_abc().ok_or(Refusal::Unreadable)?;
    let movie = icons
        .movie
        .with_sprite_copies(&copies, &abc)
        .ok_or(Refusal::Unreadable)?;
    Ok(Built { movie, exports })
}

/// The live class of `number`, when `exports` has one.
#[must_use]
pub fn live_name(exports: &Exports, number: u32) -> Option<Vec<u8>> {
    (number < 64 && exports.live & (1 << number) != 0).then(|| live_class(number))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{Inputs, KEY, MULTI, PLAYSTATION, XBOX, build, class};
    use crate::formats::abc::SPRITE_ASSET_ANCESTRY;
    use crate::formats::gfx::{Change, Contour, Edge, Movie};
    use crate::icons::fixtures::{icon_movie, known_icons};
    use crate::icons::{Glyph, ICON_CLASS, Refusal, is_icon_movie};
    use crate::labels::{self, us_printed};
    use crate::live::live_class;
    use crate::playstation::tests::title_like;

    /// A square half an em wide on the baseline, clockwise with y up.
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

    fn group(_: u32) -> Option<Vec<String>> {
        Some(vec!["W".into(), "A".into(), "S".into(), "D".into()])
    }

    fn inputs<'a>(glyph: &'a dyn Fn(char) -> Option<Glyph>) -> Inputs<'a> {
        Inputs {
            glyph,
            printed: &us_printed,
            group: &group,
        }
    }

    #[test]
    fn the_built_movie_parses_back_and_exports_every_class_it_says() {
        let own = title_like();
        let built = build(&own, &inputs(&square)).unwrap();
        let movie = Movie::parse(&built.movie).expect("a whole movie, its length in its header");
        let classes: HashSet<Vec<u8>> = movie
            .classes()
            .unwrap()
            .into_iter()
            .map(|(_, name)| name.to_vec())
            .collect();
        let exports = built.exports;
        assert!(exports.xbox.count_ones() >= 20, "{exports:?}");
        assert!(exports.playstation.count_ones() >= 20, "{exports:?}");
        assert_eq!(exports.live, exports.xbox);
        for number in 0..64 {
            for (bits, prefix) in [
                (exports.xbox, XBOX),
                (exports.playstation, PLAYSTATION),
                (exports.multi, MULTI),
            ] {
                assert_eq!(
                    classes.contains(&class(prefix, number)),
                    bits & (1 << number) != 0,
                    "{} {number}",
                    String::from_utf8_lossy(prefix)
                );
            }
        }
        // Every key with a label has its cap; the title's own classes stay.
        let caps = labels::all_caps(&us_printed);
        assert!(caps.len() > 100);
        for (cap, _) in &caps {
            assert!(exports.has_cap(*cap));
            assert!(classes.contains(&class(KEY, u32::from(*cap))));
        }
        for (_, name) in Movie::parse(&own).unwrap().classes().unwrap() {
            assert!(classes.contains(name));
        }
        // Each copied sprite places shapes of its own.
        let counts = movie.shape_counts();
        for sprite in movie.sprites().unwrap() {
            for placement in &sprite.placements {
                if let Change::Place(shape) = placement.change {
                    assert_eq!(counts.get(&shape), Some(&1));
                }
            }
        }
        // The live classes and their base are in the script, with the sprite ancestry.
        let has = |text: &[u8]| built.movie.windows(text.len()).any(|w| w == text);
        assert!(
            has(b"Icon30")
                && has(b"romevi_probe.I30")
                && has(SPRITE_ASSET_ANCESTRY[5].1.as_bytes())
        );
        assert!(
            is_icon_movie(&built.movie),
            "the copy is still an icon movie"
        );
        assert_eq!(live_class(30), b"romevi_live.Icon30");
        let _ = ICON_CLASS;
    }

    #[test]
    fn a_movie_that_is_not_the_icon_movie_or_has_no_glyphs_is_refused() {
        assert_eq!(
            build(b"GFX", &inputs(&square)).err(),
            Some(Refusal::NotIconMovie)
        );
        assert_eq!(
            build(&icon_movie(&known_icons()), &inputs(&|_| None)).err(),
            Some(Refusal::NothingDrawn)
        );
    }

    #[test]
    fn a_fixture_movie_gets_its_key_caps_and_groups() {
        let built = build(&icon_movie(&known_icons()), &inputs(&square)).unwrap();
        assert!(Movie::parse(&built.movie).is_some());
        assert!(built.exports.has_cap(0x20));
        assert!(built.exports.has_cap(labels::LOOK));
        // The groups' icons: the stick's, the pairs' and the direction pad's.
        for number in [8, 9, 10, 11, 17, 18, 19, 20, 26, 27, 28, 29, 58, 59] {
            assert!(built.exports.multi & (1 << number) != 0, "{number}");
        }
        assert_eq!(built.exports.multi & (1 << 30), 0);
    }
}
