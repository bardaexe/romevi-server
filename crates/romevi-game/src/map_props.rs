// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map's own props near a place, by model: what the game's spatial query
//! ([`crate::ui::map_parts`]) and the object pool ([`crate::map_objects`]) found, sorted and
//! told as a resource asks for them. Plain arithmetic, no game.
//!
//! A prop found in the map's parts may carry its transform's three axis rows: right, forward and
//! up, as an entity's matrix holds them. They are turned into a rotation only when they are one
//! ([`rotation_of`]): three unit rows, at right angles, right-handed. That reading of the
//! transform is ours and needs checking in the game against a prop whose heading is known;
//! anything else gives no rotation rather than a wrong one.

/// How far a found prop's rows may be from a rotation's and still count as one: each row's
/// length from 1, and each pair's dot product from 0.
pub const AXIS_TOLERANCE: f32 = 0.01;

/// Two props of the same model closer than this are one prop found twice (in the map's parts
/// and in the object pool), in metres.
pub const SAME_PLACE: f32 = 0.05;

/// The cosine of the pitch below which the heading and the roll cannot be told apart (the prop
/// points straight up or down): the roll is then 0 and the heading comes from the right row.
const STRAIGHT_UP: f32 = 1e-4;

/// A prop the game found: its 64-bit model key, its origin, and its transform's axis rows when
/// they were read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub model: u64,
    pub place: [f32; 3],
    pub axes: Option<[[f32; 3]; 3]>,
}

/// A prop as a resource is told of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prop {
    pub model: u64,
    pub position: [f32; 3],
    /// Pitch, roll and heading in degrees, as a DUI's surface takes them; none when the
    /// transform did not read as a rotation.
    pub rotation: Option<[f32; 3]>,
    /// From the place asked about, in metres.
    pub distance: f32,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The distance between two places, in metres.
pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let between = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    dot(between, between).sqrt()
}

/// Whether the three rows are a rotation: finite, each of length 1, at right angles to each
/// other, and the up row the right row crossed with the forward row.
fn is_rotation(axes: [[f32; 3]; 3]) -> bool {
    let [right, forward, up] = axes;
    let near = |value: f32, wanted: f32| (value - wanted).abs() <= AXIS_TOLERANCE;
    let turned = cross(right, forward);
    axes.iter().flatten().all(|value| value.is_finite())
        && axes.iter().all(|row| near(dot(*row, *row), 1.0))
        && near(dot(right, forward), 0.0)
        && near(dot(right, up), 0.0)
        && near(dot(forward, up), 0.0)
        && (0..3).all(|index| near(turned[index], up[index]))
}

/// Pitch, roll and heading in degrees (the game's rotation order 2: roll, then pitch, then
/// heading) of the rotation whose right, forward and up rows are `axes`; none when they are not
/// a rotation.
pub fn rotation_of(axes: [[f32; 3]; 3]) -> Option<[f32; 3]> {
    if !is_rotation(axes) {
        return None;
    }
    let [right, forward, up] = axes;
    let pitch = forward[2].clamp(-1.0, 1.0).asin();
    let (roll, heading) = if pitch.cos() > STRAIGHT_UP {
        ((-right[2]).atan2(up[2]), (-forward[0]).atan2(forward[1]))
    } else {
        (0.0, right[1].atan2(right[0]))
    };
    Some([pitch.to_degrees(), roll.to_degrees(), heading.to_degrees()])
}

/// The props of `models` within `radius` of `here`, nearest first, at most `most`. A prop found
/// twice is told once, with the rotation of the one that has it.
pub fn nearest(
    found: &[Found],
    here: [f32; 3],
    radius: f32,
    models: &[u64],
    most: usize,
) -> Vec<Prop> {
    let mut props: Vec<Prop> = Vec::new();
    for prop in found.iter().filter(|prop| models.contains(&prop.model)) {
        let away = distance(prop.place, here);
        if !away.is_finite() || away > radius {
            continue;
        }
        let rotation = prop.axes.and_then(rotation_of);
        let twin = props.iter_mut().find(|known| {
            known.model == prop.model && distance(known.position, prop.place) < SAME_PLACE
        });
        match twin {
            Some(known) => known.rotation = known.rotation.or(rotation),
            None => props.push(Prop {
                model: prop.model,
                position: prop.place,
                rotation,
                distance: away,
            }),
        }
    }
    props.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    props.truncate(most);
    props
}

#[cfg(test)]
mod tests;
