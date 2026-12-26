// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server asks of models (`romevi_session::model`): each is loaded, its size and bones
//! read from the game's memory (`romevi_game::entities::model`), told, and let go again (held
//! while it loads, [`ModelHold`], so a model another part of the framework still waits for is
//! not let go).

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::entities::model;
use romevi_session::Order;
use romevi_session::model::{Bone, Facts};
use romevi_session::packet::ToServer;

use crate::game::Game;
use crate::game::model_hold::ModelHold;

/// How long a model gets to load; then it is told without bones.
const LOADS_WITHIN: Duration = Duration::from_secs(10);
/// How long a model the game does not know is looked for again before that is told: the game knows
/// its models only some time after a join. Shorter than the server waits for an answer.
const KNOWN_WITHIN: Duration = Duration::from_secs(10);
/// The most models waiting: more than the server asks one game for at once.
const MOST: usize = 64;
/// The root of a person's skeleton. It rests turned about; in the world it is not, so what hangs
/// from it is told as if it rested straight.
const PERSON_ROOT: &str = "SKEL_ROOT";

/// The models asked for, and the answers to send.
struct Asked {
    models: VecDeque<u64>,
    since: Option<Instant>,
    /// The first model's hold while it loads.
    hold: Option<ModelHold>,
    /// Since when the game was asked for models it did not know.
    unknown: BTreeMap<u64, Instant>,
    answers: Vec<ToServer>,
}

impl Asked {
    /// The game does not know the first model: whether that is to be told now. Until then the
    /// next one has its turn, so one wrong name holds up no other.
    fn unknown(&mut self, model: u64, now: Instant) -> bool {
        let since = *self.unknown.entry(model).or_insert(now);
        if now.saturating_duration_since(since) >= KNOWN_WITHIN {
            return true;
        }
        self.models.rotate_left(1.min(self.models.len()));
        self.since = None;
        false
    }
}

static ASKED_MODELS: Mutex<Asked> = Mutex::new(Asked {
    models: VecDeque::new(),
    since: None,
    hold: None,
    unknown: BTreeMap::new(),
    answers: Vec::new(),
});

fn with<T>(f: impl FnOnce(&mut Asked) -> T) -> T {
    f(&mut ASKED_MODELS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()))
}

/// The models among the server's orders.
pub(crate) fn orders(received: &[Order]) {
    for order in received {
        if let Order::Model(ask) = order {
            with(|asked| {
                if asked.models.len() < MOST && !asked.models.contains(&ask.model) {
                    asked.models.push_back(ask.model);
                }
            });
        }
    }
}

/// The answers for the server.
pub(crate) fn requests() -> Vec<ToServer> {
    with(|asked| std::mem::take(&mut asked.answers))
}

/// The session is over: nothing is asked any more.
pub(crate) fn clear() {
    with(|asked| {
        asked.models.clear();
        asked.since = None;
        asked.hold = None;
        asked.unknown.clear();
        asked.answers.clear();
    });
}

/// Once a frame: the first model asked for is loaded, read and told.
pub(crate) fn tick(game: &Game) {
    let now = Instant::now();
    let Some((key, since)) = with(|asked| {
        let key = *asked.models.front()?;
        Some((key, *asked.since.get_or_insert(now)))
    }) else {
        return;
    };
    let late = now.saturating_duration_since(since) >= LOADS_WITHIN;
    // A streamed model whose files are not live yet is not asked of the game.
    if crate::assets::waiting(key) && !late {
        return;
    }
    let image = game.image();
    let supported = model::supported(image, image.base);
    let size = supported
        .then(|| model::size(image, image.base, key))
        .flatten();
    if supported && size.is_none() && !with(|asked| asked.unknown(key, now)) {
        return;
    }
    let mut bones = Vec::new();
    if size.is_some() {
        let mut hold = with(|asked| asked.hold.take())
            .filter(|hold| hold.model() == key)
            .unwrap_or_else(|| ModelHold::new(key));
        if !hold.request(game) && !late {
            with(|asked| asked.hold = Some(hold));
            return;
        }
        bones = model::bones(image, image.base, key);
        // Read: the hold goes, and the model is let go at the frame's end unless another
        // part of the framework holds it.
        drop(hold);
    }
    with(|asked| {
        // The session may have ended meanwhile.
        if asked.models.pop_front().is_some() {
            asked.since = None;
            asked.unknown.remove(&key);
            asked.answers.push(ToServer::Model(facts(key, size, bones)));
        }
    });
}

/// The answer for model `key`.
fn facts(key: u64, size: Option<[[f32; 3]; 2]>, bones: Vec<model::Bone>) -> Facts {
    use romevi_game::pose::math::{conj, mul, turn};
    // A person's root turned back.
    let back = bones
        .first()
        .filter(|root| root.name.eq_ignore_ascii_case(PERSON_ROOT))
        .map_or([0.0, 0.0, 0.0, 1.0], |root| conj(root.turn));
    let mut told = Facts {
        model: key,
        size,
        bones: bones
            .into_iter()
            .map(|bone| {
                Bone(
                    bone.name,
                    bone.parent.map_or(-1, |parent| parent as i16),
                    turn(back, bone.place).map(thousandths),
                    romevi_session::turn::of_quaternion(mul(back, bone.turn)).map(thousandths),
                )
            })
            .collect(),
    };
    if !told.valid() {
        told.bones.clear();
    }
    told
}

/// A millimetre, or a thousandth of a degree, is near enough.
fn thousandths(value: f32) -> f32 {
    const THOUSAND: f32 = 1000.0;
    (value * THOUSAND).round() / THOUSAND
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01)
    }

    #[test]
    fn a_model_the_game_does_not_know_is_told_only_after_a_while_and_holds_up_no_other() {
        let start = Instant::now();
        let mut asked = Asked {
            models: VecDeque::from([7, 8]),
            since: Some(start),
            hold: None,
            unknown: BTreeMap::new(),
            answers: Vec::new(),
        };
        assert!(!asked.unknown(7, start));
        assert_eq!((asked.models.front(), asked.since), (Some(&8), None));
        assert!(!asked.unknown(8, start + KNOWN_WITHIN / 2));
        assert_eq!(asked.models.front(), Some(&7));
        assert!(asked.unknown(7, start + KNOWN_WITHIN));
        assert_eq!(asked.models.front(), Some(&7), "told, not turned back");
        assert!(!asked.unknown(8, start + KNOWN_WITHIN), "its own time");
        // The session ended meanwhile.
        asked.models.clear();
        assert!(!asked.unknown(9, start));
    }

    #[test]
    fn a_person_s_root_is_told_straight_and_a_car_s_as_it_is() {
        // Rests turned half around: what hangs in front of it is behind.
        let around = [0.0, 0.0, 1.0, 0.0];
        let bones = |root: &str| {
            let bone = |name: &str, parent, place| model::Bone {
                name: name.into(),
                parent,
                place,
                turn: around,
            };
            vec![
                bone(root, None, [0.0; 3]),
                bone("hand", Some(0), [-0.5, -0.25, 0.1]),
            ]
        };
        let size = Some([[-1.0; 3], [1.0; 3]]);
        let person = facts(7, size, bones("SKEL_ROOT"));
        assert!(near(person.bones[1].2, [0.5, 0.25, 0.1]));
        assert!(near(person.bones[1].3, [0.0; 3]));
        let car = facts(7, size, bones("chassis"));
        assert!(near(car.bones[1].2, [-0.5, -0.25, 0.1]));
        assert!((car.bones[1].3[2].abs() - 180.0).abs() < 0.01);
        assert_eq!((car.bones[0].1, car.bones[1].1), (-1, 0));
    }

    #[test]
    fn an_answer_the_server_would_refuse_goes_without_its_bones() {
        let bones = vec![model::Bone {
            name: "n".repeat(100),
            parent: None,
            place: [0.0; 3],
            turn: [0.0, 0.0, 0.0, 1.0],
        }];
        let told = facts(7, Some([[0.0; 3]; 2]), bones);
        assert!(told.bones.is_empty() && told.size.is_some());
    }
}
