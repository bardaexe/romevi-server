// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the resource service carries between the host and the world each turn: the players and
//! their connections in, the host's actions and pushes out, the console's catalog.

use super::{entry, host};
use crate::app::Hub;
use crate::world::decisions::Decisions;
use romevi_script::ScriptPlayer;
use romevi_session::PlayerId;
use std::time::Instant;

/// Tell the host which connection holds each seat, and whether its game is in free roam in
/// the current world.
pub(super) fn synchronize_connections(server: &Hub, host: &mut host::Host) {
    let Ok(lobby) = server.lobby.lock() else {
        return;
    };
    for (id, seat) in &lobby.seats {
        if seat.left.is_some() || seat.connection == 0 {
            continue;
        }
        host.connection(id.get(), seat.connection);
        host.in_world(id.get(), seat.loaded == Some(lobby.world_epoch));
    }
}

/// Carry out what the resources asked of the world, hand the push streams what the resources
/// sent, and log what failed in the scripts.
pub(super) fn apply(server: &Hub, host: &mut host::Host) {
    use host::WorldAction;
    let (mut moderation, mut confirmed) = (Vec::new(), Vec::new());
    let (timing, mut decisions) = (server.blast_timing(), Decisions::default());
    {
        let mut lobby = server.lobby.lock().unwrap_or_else(|e| e.into_inner());
        for action in host.outgoing() {
            match action {
                WorldAction::Moderate(command) => moderation.push(command),
                WorldAction::Enter {
                    player,
                    connection,
                    prepared,
                } => {
                    if enter(&mut lobby, player, connection, &prepared) {
                        confirmed.push((player, prepared));
                    }
                }
                WorldAction::Despawn(player) => lobby.despawned(PlayerId::new(player)),
                WorldAction::Fight(resource, rule) => lobby.fight_rules.change(&resource, rule),
                WorldAction::Blast(resource, blast) => {
                    decisions.extend(lobby.blast_order(&resource, blast, timing));
                }
                WorldAction::Teleport(player, coords) => {
                    let Ok(pose) = romevi_session::Transform::new(coords, 0.0) else {
                        continue;
                    };
                    let id = PlayerId::new(player);
                    let allowed = lobby
                        .seats
                        .get_mut(&id)
                        .is_some_and(|seat| seat.motion.authorize_teleport(pose, Instant::now()));
                    if !allowed {
                        continue;
                    }
                    if let Some(motion) = lobby
                        .players
                        .get_mut(&id)
                        .and_then(|listed| listed.motion.as_mut())
                    {
                        motion.transform = Some(pose);
                    }
                }
            }
        }
    }
    server.dispatch(decisions);
    for command in moderation {
        let source = command.source;
        match server.moderate(command) {
            Ok(message) => host.reply(source, &message),
            Err(error) => {
                warn!("admin", "moderation failed: {error:#}");
                host.reply(
                    source,
                    "Moderation failed; check the target and server console.",
                );
            }
        }
    }
    for (player, prepared) in confirmed {
        host.entered(player, &prepared);
    }
    host.flush();
    // Everything of this step ran: what failed in it is logged, once.
    host.log_errors();
}

/// A game confirmed player `player`'s spawn on `connection`: whether the world takes it. A
/// player not yet in the world is put there.
fn enter(
    lobby: &mut crate::app::Lobby,
    player: u64,
    connection: u64,
    prepared: &entry::Prepared,
) -> bool {
    let id = PlayerId::new(player);
    let name = lobby.name(id);
    let refusal = match lobby.seats.get(&id) {
        None => Some("they left"),
        Some(seat) if seat.left.is_some() || seat.connection != connection => {
            Some("their game reconnected")
        }
        Some(seat) if seat.profile.is_none() => {
            Some("they are not signed in with a ROME VI profile")
        }
        Some(seat) if seat.loaded != Some(lobby.world_epoch) => {
            Some("their game answered before it was in free roam")
        }
        Some(_) => None,
    };
    if let Some(why) = refusal {
        warn!("player", "{name} · #{player} was not spawned: {why}");
        return false;
    }
    if !lobby.placed(id, prepared.pose(), Instant::now()) {
        warn!(
            "player",
            "{name} · #{player} was not spawned: the movement check refused the place"
        );
        return false;
    }
    true
}

/// Resources and their commands, for the console.
pub(super) fn publish(server: &Hub, host: &host::Host) {
    let (resources, categories) = host.states();
    let catalog = crate::console::Catalog {
        resources,
        categories,
        commands: host.runtime.commands(),
    };
    if let Ok(mut slot) = server.console.write() {
        *slot = catalog;
    }
}

/// The players as resources see them: every lobby player whose seat is held, in the lobby's
/// order.
pub(super) fn script_players(server: &Hub, lobby: &crate::app::Lobby) -> Vec<ScriptPlayer> {
    lobby
        .players
        .iter()
        .filter_map(|(id, listed)| {
            let seat = lobby.seats.get(id).filter(|seat| seat.left.is_none())?;
            let pose = lobby.pose(*id);
            let combat = pose.and_then(romevi_session::Transform::combat);
            let dead = pose.map(|pose| {
                seat.standing.dead()
                    || pose.action().has(romevi_session::action::DEAD)
                    || combat.is_some_and(|combat| combat.health == 0)
            });
            Some(ScriptPlayer {
                id: id.get(),
                name: listed.name.clone(),
                identifier: seat.profile.map(|profile| format!("romevi:{profile}")),
                coords: pose.map(romevi_session::Transform::position),
                dead,
                admin: server.is_admin(*id, seat),
                account: seat.account.clone(),
                health: combat.map(|_| seat.standing.health().0),
            })
        })
        .collect()
}
