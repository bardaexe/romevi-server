// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's natives behind [`Stage`]: an asset asked for and looked at, an effect played once,
//! a loop started at a place or on an entity, given its look, looked at and ended.
//!
//! The starters take the effect's hash, the place (or the entity and an offset), the rotation and
//! the scale, then three mirror flags and two more slots, all given 0 here. A loop's tint is
//! still to be seen in the game: some effects may not show it.
//!
//! The server gives a rotation in degrees. The starters take radians: neither their handlers
//! (`+0x3C16E50`) nor what they call turn it into them, as the natives that take degrees do.

use romevi_session::entity::EntityId;
use romevi_session::order::ParticlePlay;
use romevi_session::order::particles::{Look, Looped};
use serde_json::{Value, json};

use super::keep::Stage;
use crate::game::{Game, native};
use crate::world::registry;

/// The colour an effect is drawn in when it has no tint: its own.
const OWN_COLOURS: [f32; 3] = [1.0, 1.0, 1.0];

fn vector(v: [f32; 3]) -> Value {
    json!({"x": v[0], "y": v[1], "z": v[2]})
}

/// `degrees` as the starters take a rotation.
fn turned(degrees: [f32; 3]) -> Value {
    vector(degrees.map(f32::to_radians))
}

/// The starters' last five slots: no mirroring, and the two slots the game does not need here.
fn tail() -> [Value; 5] {
    [
        json!(false),
        json!(false),
        json!(false),
        json!(false),
        json!(0),
    ]
}

/// The game's particle effects, for one frame.
pub(super) struct GameParticles<'g, 'a> {
    pub game: &'g Game<'a>,
}

impl Stage for GameParticles<'_, '_> {
    fn loaded(&mut self, asset: u32) -> bool {
        if self
            .game
            .bool(native!("HAS_NAMED_PTFX_ASSET_LOADED"), &[json!(asset)])
        {
            return true;
        }
        self.game
            .run(native!("REQUEST_NAMED_PTFX_ASSET"), &[json!(asset)]);
        false
    }

    fn release(&mut self, asset: u32) {
        self.game
            .run(native!("REMOVE_NAMED_PTFX_ASSET"), &[json!(asset)]);
    }

    fn play(&mut self, play: &ParticlePlay) {
        let game = self.game;
        let [red, green, blue] = play.look.tint.unwrap_or(OWN_COLOURS);
        game.run(native!("USE_PARTICLE_FX_ASSET"), &[json!(play.asset)]);
        game.run(
            native!("SET_PARTICLE_FX_NON_LOOPED_COLOUR"),
            &[json!(red), json!(green), json!(blue)],
        );
        game.run(
            native!("SET_PARTICLE_FX_NON_LOOPED_ALPHA"),
            &[json!(play.look.alpha)],
        );
        let mut args = vec![
            json!(play.name),
            vector(play.position),
            turned(play.rotation),
            json!(play.look.scale),
        ];
        args.extend(tail());
        game.int(native!("_TRIGGER_PARTICLE_FX_NON_LOOPED_AT_COORD"), &args);
    }

    fn start(&mut self, effect: &Looped, on: Option<u128>) -> Option<i32> {
        let game = self.game;
        game.run(native!("USE_PARTICLE_FX_ASSET"), &[json!(effect.asset)]);
        let mut args = vec![json!(effect.name)];
        if let Some(guid) = on {
            args.push(crate::game::entity(guid));
        }
        args.extend([
            vector(effect.position),
            turned(effect.rotation),
            json!(effect.look.scale),
        ]);
        args.extend(tail());
        let handle = match on {
            Some(_) => game.int(native!("_START_PTFX_LOOPED_ON_ENTITY"), &args),
            None => game.int(native!("_START_PTFX_LOOPED_AT_COORD"), &args),
        }?;
        if handle == 0 {
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| {
                tracing::warn!("particles: the game started no effect for the server's")
            });
            return None;
        }
        i32::try_from(handle).ok()
    }

    fn look(&mut self, handle: i32, look: &Look) {
        let game = self.game;
        let [red, green, blue] = look.tint.unwrap_or(OWN_COLOURS);
        game.run(
            native!("SET_PARTICLE_FX_LOOPED_SCALE"),
            &[json!(handle), json!(look.scale)],
        );
        game.run(
            native!("SET_PARTICLE_FX_LOOPED_ALPHA"),
            &[json!(handle), json!(look.alpha)],
        );
        game.run(
            native!("SET_PARTICLE_FX_LOOPED_COLOUR"),
            &[
                json!(handle),
                json!(red),
                json!(green),
                json!(blue),
                json!(false),
            ],
        );
    }

    fn exists(&mut self, handle: i32) -> bool {
        self.game
            .bool(native!("DOES_PARTICLE_FX_LOOPED_EXIST"), &[json!(handle)])
    }

    fn end(&mut self, handle: i32, at_once: bool) {
        let native = if at_once {
            native!("REMOVE_PARTICLE_FX")
        } else {
            native!("STOP_PARTICLE_FX_LOOPED")
        };
        self.game.run(native, &[json!(handle), json!(false)]);
    }

    fn entity(&mut self, id: u32) -> Option<u128> {
        let guid = registry::shared_local(EntityId::new(u64::from(id))?)?;
        self.game.valid(guid).then_some(guid)
    }
}
