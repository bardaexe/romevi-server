// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map's own props near a place, for an in-game function (`MapProp.FindNear`, through the
//! runtime's bridge): the map's parts the game's spatial query finds
//! (`romevi_game::ui::map_parts`) and the game's objects in the object pool
//! (`romevi_game::map_objects`), of the models asked for, nearest first
//! (`romevi_game::map_props::nearest`).
//!
//! On a build whose spatial query is not the expected one, only the object pool is asked, and
//! the log says so once. The arguments are checked again here: the bridge is a boundary.

use std::sync::atomic::{AtomicBool, Ordering};

use romevi_game::image::Image;
use romevi_game::map_objects;
use romevi_game::map_props::{Found, Prop, nearest};
use romevi_game::ui::map_parts::{self, MOST_RADIUS};
use serde_json::{Value, json};

/// The most props one search tells.
pub(crate) const MAP_PROPS_MOST: usize = 64;
/// The most models one search names.
pub(crate) const MAP_PROPS_MODELS: usize = 16;

/// Whether the log already said that this build's spatial query is not the expected one.
static TOLD_UNSUPPORTED: AtomicBool = AtomicBool::new(false);

/// What a search asks: the place, the radius and the models.
#[derive(Debug, PartialEq)]
struct Asked {
    here: [f32; 3],
    radius: f32,
    models: Vec<u64>,
}

/// `[x, y, z, radius, [model, ...]]`, checked.
fn asked(args: &[Value]) -> Result<Asked, String> {
    let number = |index: usize| {
        args.get(index)
            .and_then(Value::as_f64)
            .map(|value| value as f32)
            .filter(|value| value.is_finite())
            .ok_or_else(|| format!("argument {} must be a number", index + 1))
    };
    let here = [number(0)?, number(1)?, number(2)?];
    let radius = number(3)?;
    if !(radius > 0.0 && radius <= MOST_RADIUS) {
        return Err(format!(
            "the radius must be more than 0 and at most {MOST_RADIUS} metres"
        ));
    }
    let models: Vec<u64> = args
        .get(4)
        .and_then(Value::as_array)
        .ok_or("the models must be a list")?
        .iter()
        // A 64-bit key comes as Lua's integer: its bits are the key.
        .map(|model| model.as_i64().map(|key| key as u64).filter(|key| *key != 0))
        .collect::<Option<_>>()
        .ok_or("a model must be a 64-bit key other than 0")?;
    if models.is_empty() || models.len() > MAP_PROPS_MODELS {
        return Err(format!("1 to {MAP_PROPS_MODELS} models"));
    }
    Ok(Asked {
        here,
        radius,
        models,
    })
}

/// The map's parts in the sphere; none (and a line in the log, once) on another build.
fn parts(image: &Image, asked: &Asked) -> Vec<Found> {
    if !map_parts::supported(image) {
        if !TOLD_UNSUPPORTED.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "map props: this game build's spatial query of the map is not the expected one; \
                 MapProp.FindNear finds only the game's objects"
            );
        }
        return Vec::new();
    }
    // SAFETY: the bridge answers only inside the frame's in-game functions, on the game's main
    // thread inside the framework's script scope (`ingame::scripts`).
    unsafe { map_parts::near(image, asked.here, asked.radius) }.unwrap_or_default()
}

/// The game's objects in the sphere, from the object pool; none when it is not trusted now.
fn objects(image: &Image, asked: &Asked) -> Vec<Found> {
    if !map_objects::supported(image) {
        return Vec::new();
    }
    let table = map_objects::table(image.base);
    let Ok(seen) = map_objects::near(image, table, asked.here, asked.radius) else {
        return Vec::new();
    };
    seen.iter()
        .filter_map(|object| {
            Some(Found {
                model: map_objects::model_key(image, object.archetype)?,
                place: object.position,
                axes: None,
            })
        })
        .collect()
}

fn told(prop: &Prop) -> Value {
    let mut value = json!({
        // As Lua's integer, whose bits are the key.
        "model": prop.model as i64,
        "position": prop.position,
        "distance": prop.distance,
    });
    if let Some(rotation) = prop.rotation {
        value["rotation"] = json!(rotation);
    }
    value
}

/// The bridge's answer to a search: one object per prop, nearest first, or why not.
pub(crate) fn near(image: &Image, args: &[Value]) -> Result<Vec<Value>, String> {
    let asked = asked(args)?;
    let mut found = parts(image, &asked);
    found.extend(objects(image, &asked));
    let props = nearest(
        &found,
        asked.here,
        asked.radius,
        &asked.models,
        MAP_PROPS_MOST,
    );
    Ok(props.iter().map(told).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_is_checked_again_at_the_bridge() {
        let good = asked(&[
            json!(1.0),
            json!(2.0),
            json!(3.0),
            json!(5.0),
            json!([-1, 7]),
        ]);
        assert_eq!(
            good,
            Ok(Asked {
                here: [1.0, 2.0, 3.0],
                radius: 5.0,
                models: vec![u64::MAX, 7],
            })
        );
        for args in [
            vec![json!(1.0), json!(2.0), json!(3.0), json!(0.0), json!([7])],
            vec![json!(1.0), json!(2.0), json!(3.0), json!(51.0), json!([7])],
            vec![json!(1.0), json!(2.0), json!(3.0), json!(5.0), json!([])],
            vec![json!(1.0), json!(2.0), json!(3.0), json!(5.0), json!([0])],
            vec![json!(1.0), json!("y"), json!(3.0), json!(5.0), json!([7])],
            vec![
                json!(1.0),
                json!(2.0),
                json!(3.0),
                json!(5.0),
                json!(vec![7; 17]),
            ],
        ] {
            assert!(asked(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn a_prop_is_told_with_its_rotation_only_when_it_has_one() {
        let prop = Prop {
            model: u64::MAX,
            position: [1.0, 2.0, 3.0],
            rotation: None,
            distance: 2.0,
        };
        assert_eq!(
            told(&prop),
            json!({"model": -1, "position": [1.0, 2.0, 3.0], "distance": 2.0})
        );
        let turned = Prop {
            rotation: Some([0.0, 0.0, 90.0]),
            ..prop
        };
        assert_eq!(told(&turned)["rotation"], json!([0.0, 0.0, 90.0]));
    }
}
