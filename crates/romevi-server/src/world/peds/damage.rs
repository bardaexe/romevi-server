// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Hits on shared peds and their deaths, as the referee judges them: the rate of a ped's shots,
//! a ped as a fighter, and what resources hear.
use std::time::{Duration, Instant};

use romevi_session::entity::{EntityId, Kind, ped_flag};
use romevi_session::{PlayerId, resource::Event};
use serde_json::json;

use super::PED_DIED;
use crate::world::entities::{Life, Registry};
use crate::world::fights::{self, Fighter};

/// A shot from a ped, within the rate any weapon allows.
pub(crate) fn shoot(life: &mut Life, now: Instant) -> bool {
    match &mut life.shots {
        Some((since, count)) if now.saturating_duration_since(*since) < Duration::from_secs(1) => {
            *count += 1;
            *count <= fights::MAX_SHOTS_PER_SECOND
        }
        shots => {
            *shots = Some((now, 1));
            true
        }
    }
}

/// A shared ped as the referee sees it; none for another entity.
pub(crate) fn fighter(registry: &Registry, id: EntityId) -> Option<Fighter<'_>> {
    let entity = registry.get(id).filter(|entity| entity.kind == Kind::Ped)?;
    Some(Fighter {
        id: u64::from(id.get()),
        dead: entity.dead(),
        history: &entity.life.history,
        position: Some(entity.position()),
        player: false,
        slack: fights::ORIGIN_SLACK,
    })
}

/// Whether `target` is a ped a resource made invincible.
pub(crate) fn invincible(registry: &Registry, target: u64) -> bool {
    EntityId::new(target)
        .and_then(|id| registry.get(id))
        .and_then(|entity| entity.ped())
        .is_some_and(|ped| ped.flags & ped_flag::INVINCIBLE != 0)
}

/// A hit the referee took.
pub(crate) struct Blow {
    /// Who hit: a player's id or a ped's.
    pub attacker: u64,
    /// The game that claimed it.
    pub claimant: PlayerId,
    pub weapon: u32,
    /// Points of a 100-point bar.
    pub points: f32,
    pub bone: u32,
}

/// The source resources hear an event with: the player, or 0 for a ped.
pub(crate) fn source(attacker: u64) -> u64 {
    if EntityId::new(attacker).is_some() {
        0
    } else {
        attacker
    }
}

/// What a ped's death makes the resources hear: `bone`, the killing blow's (0: none or unknown).
pub(crate) fn died_event(
    ped: EntityId,
    killer: Option<u64>,
    weapon: u32,
    bone: u32,
) -> Option<(u64, Event)> {
    Event::new(
        PED_DIED,
        vec![json!({
            "ped": ped.get(),
            "killer": killer,
            "weapon": weapon,
            "bone": bone,
            "part": fights::part(bone),
        })],
    )
    .ok()
    .map(|event| (killer.map_or(0, source), event))
}

/// The killer a death in a ped's own game is credited to.
pub(crate) fn credited(life: &Life, now: Instant) -> (Option<u64>, u32) {
    life.last_hurt
        .filter(|(_, _, when)| now.saturating_duration_since(*when) <= fights::KILL_CREDIT)
        .map_or((None, 0), |(killer, weapon, _)| (Some(killer), weapon))
}
