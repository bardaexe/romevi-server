// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Angles between the game and ROME VI. **The game's natives count radians** (every native here
//! that takes or gives a heading or a rotation; only a camera's field of view is degrees).
//! ROME VI counts degrees wherever a script, a view, a body or a file has a rotation, and
//! radians only in a pose's heading (`romevi_session::Transform`). So each native with a rotation
//! is called through here, and nothing else turns one unit into the other for it.
//!
//! How the unit is known, read in the game's code: `GET_ENTITY_ROTATION` and the cameras' end in
//! an arc tangent handed out as it is (`+0x1B4F1D0`); `SET_ENTITY_ROTATION`, `SET_CAM_ROT` and
//! `ATTACH_ENTITY_TO_ENTITY` take the sine and cosine of what they are given
//! (`+0x1B3AEA0`, `+0x3C36900`), a marker's drawing too (`+0x39FB9F0`). docs/design/ANGLES.md
//! lists them all.

use serde_json::{Value, json};

use super::local::ROTATION_ORDER;
use super::motion::vector;
use super::{Game, NamedNative, native};

/// A rotation of ROME VI's (degrees) as a native takes it.
pub(crate) fn to_game(rotation: [f32; 3]) -> [f32; 3] {
    rotation.map(f32::to_radians)
}

/// A rotation a native gave, as ROME VI counts it (degrees).
pub(crate) fn from_game(rotation: [f32; 3]) -> [f32; 3] {
    rotation.map(f32::to_degrees)
}

/// How `entity` is turned: pitch, roll and heading in degrees.
pub(crate) fn rotation(game: &Game, entity: &Value) -> Option<[f32; 3]> {
    game.vector(
        native!("GET_ENTITY_ROTATION"),
        &[entity.clone(), json!(ROTATION_ORDER)],
    )
    .map(from_game)
}

/// The arguments of `SET_ENTITY_ROTATION` that turn `entity` to `rotation` (degrees).
pub(crate) fn turning(entity: &Value, rotation: [f32; 3]) -> [Value; 4] {
    [
        entity.clone(),
        vector(to_game(rotation)),
        json!(ROTATION_ORDER),
        json!(true),
    ]
}

/// Turn `entity` to `rotation`: pitch, roll and heading in degrees.
pub(crate) fn turn(game: &Game, entity: &Value, rotation: [f32; 3]) {
    game.run(native!("SET_ENTITY_ROTATION"), &turning(entity, rotation));
}

/// How the camera `native` names is turned: pitch, roll and heading in degrees.
pub(crate) fn camera(game: &Game, native: &'static NamedNative) -> Option<[f32; 3]> {
    game.vector(native, &[json!(ROTATION_ORDER)]).map(from_game)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rotation_reaches_the_game_in_radians_and_comes_back_in_degrees() {
        let turned = [10.0, -20.0, 179.99];
        let given = to_game(turned);
        assert!((given[2] - 3.1414).abs() < 1e-3, "{given:?}");
        for (back, was) in from_game(given).into_iter().zip(turned) {
            assert!((back - was).abs() < 1e-3);
        }
        let entity = json!("000000000000000A000000000000000B");
        let arguments = turning(&entity, [0.0, 0.0, 90.0]);
        let heading = arguments[1]["z"].as_f64().unwrap();
        assert!((heading - std::f64::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(arguments[2], json!(2));
    }
}
