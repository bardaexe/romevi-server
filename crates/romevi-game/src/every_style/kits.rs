// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Portions from ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit 1e21ca9e),
// Copyright (c) 2026 iMex6K, under the GNU General Public License version 3.
// Changed by the ROME VI contributors, 2026.

//! The tables taken from ExtendedShops (`data/`, written by `tools/every-style/generate.py`): which
//! street person's model brings each style into the kit store (its `npc_kit_models.hpp`), and the
//! 3D models made for one body that exist for the other (its `rig_pairs.hpp`), read once.

use std::sync::LazyLock;

/// A body a style's 3D model is made for: the game names its models with it (`fr1` the female
/// body, `mr1` the male body).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Body {
    Female,
    Male,
}

/// The models whose body is known: the character screen's two street people (`m_bil_fun_m_00`,
/// `m_bil_fun_f_00`) and the two story characters (`player_story000_01`, `player_story000_00`),
/// by their 64-bit keys as ExtendedShops' `npc_kit_models.hpp` lists them.
const BODIES: [(u64, Body); 4] = [
    (0xF696_E2E6_6386_F821, Body::Male),
    (0xF78B_B15D_0A04_C78B, Body::Female),
    (0xFBF1_DAE4_1545_B75D, Body::Male),
    (0x6B13_B6B4_3F95_9856, Body::Female),
];

/// The body of a person's model, when it is one of the known ones.
pub fn body_of_model(model: u64) -> Option<Body> {
    BODIES
        .iter()
        .find(|(known, _)| *known == model)
        .map(|(_, body)| *body)
}

/// Which model's first outfit brings each style: one line a model.
const KIT_MODELS: &str = include_str!("data/kit_models.txt");
/// A model for one body, the same model for the other, and that other body.
const RIG_PAIRS: &str = include_str!("data/rig_pairs.txt");

/// A comment line of the tables.
const COMMENT: char = '#';

/// `(kit, model)`, sorted by kit.
static KIT_MODEL: LazyLock<Vec<(u32, u64)>> =
    LazyLock::new(|| parse_kit_models(KIT_MODELS).unwrap_or_default());
/// `(model, body, model for that body)`.
static PAIRS: LazyLock<Vec<RigPair>> =
    LazyLock::new(|| parse_rig_pairs(RIG_PAIRS).unwrap_or_default());

/// A 3D model and the same model for another body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RigPair {
    pub from: u64,
    pub to: u64,
    pub body: Body,
}

/// The street person's model whose first outfit brings `kit` into the kit store, when the game's
/// kit files name one.
pub fn model_of_kit(kit: u32) -> Option<u64> {
    let table = &*KIT_MODEL;
    table
        .binary_search_by_key(&kit, |(listed, _)| *listed)
        .ok()
        .map(|at| table[at].1)
}

/// The same model as `model`, made for `body`, when there is one.
pub fn pair_for(model: u64, body: Body) -> Option<u64> {
    PAIRS
        .iter()
        .find(|pair| pair.from == model && pair.body == body)
        .map(|pair| pair.to)
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with(COMMENT))
}

fn hex64(word: &str) -> Result<u64, String> {
    u64::from_str_radix(word, 16).map_err(|_| format!("not a 64-bit key: {word}"))
}

/// `model kit kit ...` lines into `(kit, model)` sorted by kit; a kit on two lines is an error.
pub fn parse_kit_models(text: &str) -> Result<Vec<(u32, u64)>, String> {
    let mut out = Vec::new();
    for line in lines(text) {
        let mut words = line.split_whitespace();
        let model = hex64(words.next().unwrap_or_default())?;
        for word in words {
            let kit = u32::from_str_radix(word, 16).map_err(|_| format!("not a kit: {word}"))?;
            out.push((kit, model));
        }
    }
    out.sort_unstable();
    if let Some(twice) = out.windows(2).find(|pair| pair[0].0 == pair[1].0) {
        return Err(format!("kit {:08X} is on two lines", twice[0].0));
    }
    Ok(out)
}

/// `from to female|male # note` lines.
pub fn parse_rig_pairs(text: &str) -> Result<Vec<RigPair>, String> {
    let mut out = Vec::new();
    for line in lines(text) {
        let fields = line.split(COMMENT).next().unwrap_or_default();
        let words: Vec<&str> = fields.split_whitespace().collect();
        let [from, to, body] = words[..] else {
            return Err(format!("not a pair: {line}"));
        };
        let body = match body {
            "female" => Body::Female,
            "male" => Body::Male,
            other => return Err(format!("not a body: {other}")),
        };
        out.push(RigPair {
            from: hex64(from)?,
            to: hex64(to)?,
            body,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_read_whole() {
        let kits = parse_kit_models(KIT_MODELS).unwrap();
        assert!(kits.len() > 4000, "every style a model brings");
        let pairs = parse_rig_pairs(RIG_PAIRS).unwrap();
        assert!(pairs.len() > 10);
        for pair in &pairs {
            assert_ne!(pair.from, pair.to);
        }
    }

    #[test]
    fn a_style_is_brought_by_its_model_and_a_grill_has_a_pair_each_way() {
        // A hairstyle of the character screen's male lists: each style is listed with one model
        // whose outfit brings it, here another street person's.
        assert_eq!(model_of_kit(0x2DCF_AC58), Some(0xB46A_7A51_2AEC_747B));
        assert_eq!(model_of_kit(0x0000_0001), None);
        // The male grill on the female body, and the female one on the male body.
        let male_grill = 0x2767_914A_D41E_AA07;
        let female_grill = 0x9B29_D574_E588_E437;
        assert_eq!(pair_for(male_grill, Body::Female), Some(female_grill));
        assert_eq!(pair_for(female_grill, Body::Male), Some(male_grill));
        assert_eq!(pair_for(male_grill, Body::Male), None);
    }

    #[test]
    fn the_bodies_are_the_screen_s_and_the_story_characters() {
        assert_eq!(body_of_model(0xF696_E2E6_6386_F821), Some(Body::Male));
        assert_eq!(body_of_model(0xF78B_B15D_0A04_C78B), Some(Body::Female));
        assert_eq!(body_of_model(1), None);
    }

    #[test]
    fn bad_lines_are_refused() {
        assert!(parse_kit_models("XYZ 1").is_err());
        assert!(parse_kit_models("1 0000000A\n2 0000000A").is_err());
        assert!(parse_rig_pairs("1 2 child").is_err());
        assert!(parse_rig_pairs("1 2").is_err());
        assert_eq!(
            parse_rig_pairs("# a note\n1 2 male # x -> y").unwrap(),
            vec![RigPair {
                from: 1,
                to: 2,
                body: Body::Male
            }]
        );
    }
}
