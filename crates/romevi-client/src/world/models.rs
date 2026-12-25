// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server asks of models (`romevi_session::model`): each is loaded, its size and bones
//! read from the game's memory (`romevi_game::entities::model`), told, and let go again (held
//! while it loads, [`ModelHold`], so a model another part of the framework still waits for is
//! not let go).

use std::collections::VecDeque;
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
    answers: Vec<ToServer>,
}

static ASKED_MODELS: Mutex<Asked> = Mutex::new(Asked {
    models: VecDeque::new(),
    since: None,
    hold: None,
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
    let size = model::supported(image, image.base)
        .then(|| model::size(image, image.base, key))
        .flatten();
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
