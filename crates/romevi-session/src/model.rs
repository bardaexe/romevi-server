// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a model is (protocol 40): its size and its bones, by name. The server asks one game for a
//! model it does not know yet ([`crate::Order::Model`]); the game answers with what it reads of
//! its own files ([`crate::packet::ToServer::Model`]).

use serde::{Deserialize, Serialize};

/// The most bones a model has here: what a game sends past them is refused.
pub const MAX_BONES: usize = 2048;
/// The longest bone name.
pub const MAX_BONE_NAME: usize = 64;
/// How far a bone or a corner of the box may be from the model's origin, in metres.
pub const MAX_REACH: f32 = 2000.0;

/// The server's question: a model's key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    pub model: u64,
}

/// One bone, in the model's frame (right, front, up from its origin), as it is with no door open
/// and no animation played.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bone(
    /// Its name.
    pub String,
    /// The bone it hangs from, by its place in the list; -1 for none.
    pub i16,
    /// Where it is, in metres.
    pub [f32; 3],
    /// How it is turned ([`crate::turn`]).
    pub [f32; 3],
);

/// A game's answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Facts {
    pub model: u64,
    /// The box around it: its lowest and its highest corner; none when the game has no such model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[[f32; 3]; 2]>,
    /// Its bones, in the game's order; empty for a model without any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bones: Vec<Bone>,
}

fn within(v: &[f32; 3]) -> bool {
    v.iter()
        .all(|part| part.is_finite() && part.abs() <= MAX_REACH)
}

impl Facts {
    /// Whether a game's answer can be one: numbers in reach, names that are names, bones that hang
    /// from bones before them.
    pub fn valid(&self) -> bool {
        let size = self.size.is_none_or(|[low, high]| {
            within(&low) && within(&high) && low.iter().zip(high).all(|(low, high)| *low <= high)
        });
        size && self.bones.len() <= MAX_BONES
            && (self.size.is_some() || self.bones.is_empty())
            && self
                .bones
                .iter()
                .enumerate()
                .all(|(index, Bone(name, parent, at, rotation))| {
                    (1..=MAX_BONE_NAME).contains(&name.len())
                        && name
                            .bytes()
                            .all(|byte| byte.is_ascii_graphic() || byte == b' ')
                        && (-1..index as i64).contains(&i64::from(*parent))
                        && within(at)
                        && within(rotation)
                })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car() -> Facts {
        Facts {
            model: 7,
            size: Some([[-1.0, -2.5, -0.5], [1.0, 2.5, 1.0]]),
            bones: vec![
                Bone("chassis".into(), -1, [0.0; 3], [0.0; 3]),
                Bone("boot".into(), 0, [0.0, -2.0, 0.5], [0.0; 3]),
            ],
        }
    }

    #[test]
    fn an_answer_that_is_not_a_model_is_refused() {
        assert!(car().valid());
        let unknown = Facts {
            model: 7,
            size: None,
            bones: Vec::new(),
        };
        assert!(unknown.valid());
        let broken: [fn(&mut Facts); 7] = [
            |facts| facts.size = Some([[1.0; 3], [0.0; 3]]),
            |facts| facts.size = Some([[f32::NAN; 3], [0.0; 3]]),
            |facts| facts.size = None,
            |facts| facts.bones[1].0 = String::new(),
            |facts| facts.bones[1].0 = "bo\not".into(),
            |facts| facts.bones[1].1 = 1,
            |facts| facts.bones[1].2 = [MAX_REACH * 2.0, 0.0, 0.0],
        ];
        for (index, edit) in broken.iter().enumerate() {
            let mut facts = car();
            edit(&mut facts);
            assert!(!facts.valid(), "{index}");
        }
    }
}
