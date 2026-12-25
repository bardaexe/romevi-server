// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The particle effect orders' samples for the orders' tests.
use super::particles::{Look, Looped};
use super::*;
use crate::resource::Event;
use serde_json::json;

/// The hash of an effect's asset and of its name, for the samples.
const ASSET: u32 = 0x5A1C_0D2E;
const NAME: u32 = 0x0BAD_CAFE;

/// `samples` with the particle orders' added.
pub(super) fn with(mut samples: Vec<(Order, Event)>) -> Vec<(Order, Event)> {
    samples.extend(particles());
    samples
}

/// The particle orders, new in protocol 41: no event carried them before; each sample's event is
/// its fields.
fn particles() -> Vec<(Order, Event)> {
    let old = |name: &str, args| Event::new(name, args).unwrap();
    let tinted = Look {
        scale: 2.0,
        alpha: 0.5,
        tint: Some([1.0, 0.0, 0.0]),
    };
    vec![
        (
            Order::ParticlePlay(ParticlePlay {
                asset: ASSET,
                name: NAME,
                position: [1.0, -2.5, 30.25],
                rotation: [0.0, 0.0, 90.0],
                look: tinted,
            }),
            old(
                PARTICLE_PLAY,
                vec![json!({
                    "asset": ASSET, "name": NAME, "position": [1.0f32, -2.5f32, 30.25f32],
                    "rotation": [0.0f32, 0.0f32, 90.0f32],
                    "look": {"scale": 2.0f32, "alpha": 0.5f32, "tint": [1.0f32, 0.0f32, 0.0f32]},
                })],
            ),
        ),
        (
            Order::ParticlesPut(ParticlesPut {
                effects: vec![Looped {
                    id: 3,
                    asset: ASSET,
                    name: NAME,
                    position: [0.0, 0.0, 1.0],
                    rotation: [0.0; 3],
                    entity: Some(1_048_576),
                    look: Look::default(),
                }],
            }),
            old(
                PARTICLES_PUT,
                vec![json!({"effects": [{
                    "id": 3u32, "asset": ASSET, "name": NAME, "position": [0.0f32, 0.0f32, 1.0f32],
                    "rotation": [0.0f32, 0.0f32, 0.0f32], "entity": 1_048_576u32,
                    "look": {"scale": 1.0f32, "alpha": 1.0f32},
                }]})],
            ),
        ),
        (
            Order::ParticlesStop(ParticlesStop {
                ids: vec![3, 4],
                at_once: true,
            }),
            old(
                PARTICLES_STOP,
                vec![json!({"ids": [3u32, 4u32], "at_once": true})],
            ),
        ),
    ]
}
