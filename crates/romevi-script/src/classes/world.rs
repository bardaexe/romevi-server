// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Explosions, projectiles and fire, for server resources (phase 3 of
//! `docs/design/SERVER-AUTHORITY.md`). The server decides every explosion, launch and fire a game
//! claims, and computes the damage to players from distance; resources set the rules it decides
//! by (`Fight`, `World`), and can make explosions and fires of their own.

/// What a resource sets or does for explosions, projectiles and fire; the server applies it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "blast", rename_all = "snake_case")]
pub enum Blast {
    /// An explosion type allowed or not; no type: every type (and each type's own setting is
    /// forgotten).
    ExplosionAllowed {
        kind: Option<u32>,
        allowed: bool,
    },
    /// An explosion type's damage at the centre (points of a 100-point bar) and the radius it
    /// reaches; no damage: the table's again.
    ExplosionDamage {
        kind: u32,
        damage: Option<f32>,
        radius: Option<f32>,
    },
    /// A projectile's weapon allowed or not; no weapon: every weapon.
    ProjectileAllowed {
        weapon: Option<u32>,
        allowed: bool,
    },
    FireAllowed {
        allowed: bool,
    },
    /// A zone where no explosion, launch or fire is taken: a circle on the ground, any height;
    /// no radius removes it.
    Zone {
        name: String,
        center: [f32; 3],
        radius: Option<f32>,
    },
    /// The server's own explosion.
    Explode {
        at: [f32; 3],
        kind: u32,
        scale: f32,
        owner: Option<u64>,
    },
    /// The server's own fire: in the world, or on `player`.
    Ignite {
        at: [f32; 3],
        owner: Option<u64>,
        player: Option<u64>,
    },
}
