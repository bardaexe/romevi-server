// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Area` (`api/area.lua`): a resource's own places in the world, a sphere, a box or a polygon
//! with a floor and a ceiling, and who is in each. After the players change (the server hands
//! the runtime their accepted positions), each area is checked against them, and the resource
//! that made it hears `Area.OnEntered` and `Area.OnLeft`. Nothing here reaches a game.

use crate::runtime::{Resource, Runtime, ScriptPlayer};
use mlua::{Lua, MultiValue, Table, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// The most areas one resource has.
pub(crate) const MAX_AREAS: usize = 1024;
/// The most corners of a polygon.
pub(crate) const MAX_CORNERS: usize = 64;
/// The fewest corners of a polygon.
const MIN_CORNERS: usize = 3;
/// The largest radius or side, in metres.
pub(crate) const MAX_SIZE: f32 = 10_000.0;

/// Where an area is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shape {
    Sphere {
        center: [f32; 3],
        radius: f32,
    },
    /// A box turned by a heading about the vertical: its own `y` side points along the heading,
    /// as an entity's front does (0 north, counter-clockwise).
    Box {
        center: [f32; 3],
        half: [f32; 3],
        cos: f32,
        sin: f32,
    },
    /// Corners on the ground plan, between a floor and a ceiling.
    Polygon {
        corners: Vec<[f32; 2]>,
        floor: f32,
        ceiling: f32,
    },
}

impl Shape {
    /// A box of `size` (its full sides) at `center`, turned by `heading` degrees.
    pub(crate) fn turned_box(center: [f32; 3], size: [f32; 3], heading: f32) -> Self {
        let radians = heading.to_radians();
        Self::Box {
            center,
            half: size.map(|side| side / 2.0),
            cos: radians.cos(),
            sin: radians.sin(),
        }
    }

    /// Whether the shape's numbers are usable: finite, sizes above 0 and at most [`MAX_SIZE`],
    /// a polygon of [`MIN_CORNERS`] to [`MAX_CORNERS`] corners with its floor not above its
    /// ceiling.
    pub(crate) fn valid(&self) -> bool {
        let size = |value: f32| value.is_finite() && value > 0.0 && value <= MAX_SIZE;
        match self {
            Self::Sphere { center, radius } => {
                center.iter().all(|v| v.is_finite()) && size(*radius)
            }
            Self::Box {
                center,
                half,
                cos,
                sin,
            } => {
                center.iter().all(|v| v.is_finite())
                    && half.iter().all(|v| size(*v * 2.0))
                    && cos.is_finite()
                    && sin.is_finite()
            }
            Self::Polygon {
                corners,
                floor,
                ceiling,
            } => {
                (MIN_CORNERS..=MAX_CORNERS).contains(&corners.len())
                    && corners.iter().flatten().all(|v| v.is_finite())
                    && !floor.is_nan()
                    && !ceiling.is_nan()
                    && floor <= ceiling
            }
        }
    }

    /// Whether `point` is inside, its edge included.
    pub(crate) fn contains(&self, point: [f32; 3]) -> bool {
        match self {
            Self::Sphere { center, radius } => {
                let squared: f32 = (0..3).map(|i| (point[i] - center[i]).powi(2)).sum();
                squared <= radius * radius
            }
            Self::Box {
                center,
                half,
                cos,
                sin,
            } => {
                let [dx, dy, dz] = [0, 1, 2].map(|i| point[i] - center[i]);
                let across = dx * cos + dy * sin;
                let along = -dx * sin + dy * cos;
                across.abs() <= half[0] && along.abs() <= half[1] && dz.abs() <= half[2]
            }
            Self::Polygon {
                corners,
                floor,
                ceiling,
            } => (*floor..=*ceiling).contains(&point[2]) && within(corners, point[0], point[1]),
        }
    }
}

/// Whether `(x, y)` is inside the polygon of `corners`: a ray to the east crosses its edges an
/// odd number of times.
fn within(corners: &[[f32; 2]], x: f32, y: f32) -> bool {
    let mut inside = false;
    let mut previous = corners[corners.len() - 1];
    for &corner in corners {
        let [x1, y1] = previous;
        let [x2, y2] = corner;
        if (y1 > y) != (y2 > y) {
            let crossing = x1 + (y - y1) * (x2 - x1) / (y2 - y1);
            if x < crossing {
                inside = !inside;
            }
        }
        previous = corner;
    }
    inside
}

/// One area and who was in it at the last check.
#[derive(Debug)]
struct Area {
    shape: Shape,
    inside: BTreeSet<u64>,
}

/// A player came into an area (`entered`) or went out of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Crossing {
    pub area: u64,
    pub player: u64,
    pub entered: bool,
}

/// A resource's areas.
#[derive(Debug, Default)]
pub(crate) struct Areas {
    areas: BTreeMap<u64, Area>,
    /// The last id given.
    last: u64,
    /// The players the areas were last checked against; a check with the same list and no
    /// new area changes nothing.
    checked: Option<Arc<[ScriptPlayer]>>,
}

impl Areas {
    /// A new area; none when the resource has [`MAX_AREAS`] already or the shape is not
    /// usable. Who is in it is known at the next check.
    pub(crate) fn add(&mut self, shape: Shape) -> Option<u64> {
        if self.areas.len() >= MAX_AREAS || !shape.valid() {
            return None;
        }
        self.last += 1;
        let area = Area {
            shape,
            inside: BTreeSet::new(),
        };
        self.areas.insert(self.last, area);
        self.checked = None;
        Some(self.last)
    }

    /// Takes area `id` away, without telling anyone left; whether it was there.
    pub(crate) fn remove(&mut self, id: u64) -> bool {
        self.areas.remove(&id).is_some()
    }

    /// Whether area `id` holds `point`; none when there is no such area.
    pub(crate) fn contains(&self, id: u64, point: [f32; 3]) -> Option<bool> {
        Some(self.areas.get(&id)?.shape.contains(point))
    }

    /// Who was in area `id` at the last check, by id; none when there is no such area.
    pub(crate) fn players(&self, id: u64) -> Option<Vec<u64>> {
        Some(self.areas.get(&id)?.inside.iter().copied().collect())
    }

    /// Check every area against `players` (by their accepted positions): who came in and who
    /// went out since the last check, by area, then by player. A player without a position is
    /// in no area; one who left the server is forgotten without a crossing.
    pub(crate) fn check(&mut self, players: &Arc<[ScriptPlayer]>) -> Vec<Crossing> {
        if self
            .checked
            .as_ref()
            .is_some_and(|checked| Arc::ptr_eq(checked, players))
        {
            return Vec::new();
        }
        self.checked = Some(Arc::clone(players));
        let present: BTreeSet<u64> = players.iter().map(|player| player.id).collect();
        let mut crossings = Vec::new();
        for (&id, area) in &mut self.areas {
            area.inside.retain(|player| present.contains(player));
            for player in players.iter() {
                let now = player
                    .coords
                    .is_some_and(|coords| area.shape.contains(coords));
                let before = area.inside.contains(&player.id);
                if now == before {
                    continue;
                }
                if now {
                    area.inside.insert(player.id);
                } else {
                    area.inside.remove(&player.id);
                }
                crossings.push(Crossing {
                    area: id,
                    player: player.id,
                    entered: now,
                });
            }
        }
        crossings
    }
}

/// A shape from what `area.lua` hands over: `{ kind = 'sphere', center, radius }`,
/// `{ kind = 'box', center, size, heading }` or `{ kind = 'polygon', corners, floor, ceiling }`,
/// each point a list of numbers.
fn shape(table: &Table) -> mlua::Result<Option<Shape>> {
    let point = |name: &str| -> mlua::Result<[f32; 3]> {
        let values: Vec<f32> = table.get(name)?;
        Ok([0, 1, 2].map(|i| values.get(i).copied().unwrap_or(f32::NAN)))
    };
    let kind: String = table.get("kind")?;
    Ok(match kind.as_str() {
        "sphere" => Some(Shape::Sphere {
            center: point("center")?,
            radius: table.get("radius")?,
        }),
        "box" => Some(Shape::turned_box(
            point("center")?,
            point("size")?,
            table.get("heading")?,
        )),
        "polygon" => {
            let corners: Vec<Vec<f32>> = table.get("corners")?;
            let corners = corners
                .iter()
                .map(|corner| [0, 1].map(|i| corner.get(i).copied().unwrap_or(f32::NAN)))
                .collect();
            Some(Shape::Polygon {
                corners,
                floor: table.get("floor")?,
                ceiling: table.get("ceiling")?,
            })
        }
        _ => None,
    })
}

/// The primitives of `Area`: `P.areaCreate(shape)` an id, or nil when the resource is at its
/// limit; `P.areaDelete(id)` whether it was there; `P.areaContains(id, x, y, z)`;
/// `P.areaPlayers(id)` the ids in it (nil when there is no such area).
pub(crate) fn primitives(resource: &Resource, primitives: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "areaCreate",
        lua.create_function(move |_, table: Table| {
            let Some(shape) = shape(&table)? else {
                return Err(mlua::Error::runtime("areaCreate: no such shape"));
            };
            Ok(super::lock(&state)?.areas.add(shape))
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "areaDelete",
        lua.create_function(move |_, id: u64| Ok(super::lock(&state)?.areas.remove(id)))?,
    )?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "areaContains",
        lua.create_function(move |_, (id, x, y, z): (u64, f32, f32, f32)| {
            Ok(super::lock(&state)?.areas.contains(id, [x, y, z]))
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "areaPlayers",
        lua.create_function(move |_, id: u64| Ok(super::lock(&state)?.areas.players(id)))?,
    )
}

impl Runtime {
    /// Check each running resource's areas against the players, and tell each resource who
    /// came into and went out of its own: `Area.OnEntered` and `Area.OnLeft`.
    pub(crate) fn check_areas(&mut self) {
        let mut told = Vec::new();
        for (name, resource) in &self.resources {
            let Ok(mut state) = resource.state.lock() else {
                continue;
            };
            let players = Arc::clone(&state.players);
            for crossing in state.areas.check(&players) {
                told.push((name.clone(), crossing));
            }
        }
        for (owner, crossing) in told {
            let hook = if crossing.entered {
                "Area.OnEntered"
            } else {
                "Area.OnLeft"
            };
            self.fire_with(hook, |name, lua| crossing_args(lua, name, &owner, crossing));
        }
    }
}

/// What a hook of `crossing` hands resource `name`: the owner, the area and the player, or
/// nothing for every other resource.
fn crossing_args(
    lua: &Lua,
    name: &str,
    owner: &str,
    crossing: Crossing,
) -> mlua::Result<MultiValue> {
    if name != owner {
        return Ok(MultiValue::new());
    }
    let owner = Value::String(lua.create_string(owner)?);
    let id = |value: u64| Value::Integer(i64::try_from(value).unwrap_or(i64::MAX));
    Ok(MultiValue::from_vec(vec![
        owner,
        id(crossing.area),
        id(crossing.player),
    ]))
}

#[cfg(test)]
mod tests;
