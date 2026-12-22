// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the resource service carries between the host and the world each turn: the players and
//! their connections in, the host's actions and pushes out, the console's catalog.

use super::{entry, host};
use crate::app::Hub;
use crate::world::decisions::Decisions;
use crate::world::fastenings::Ended;
use romevi_guard_api::facts::Stage;
use romevi_script::ScriptPlayer;
use romevi_session::PlayerId;
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

/// What the script thread reads of the world for a turn or its requests, under one lock: the
/// players when they changed, and the seats held now.
pub(super) struct Seen {
    /// The players as resources see them, when they changed since the host was last told.
    players: Option<Vec<ScriptPlayer>>,
    /// Each seat whose connection has not ended, by player: the connection that holds it, and
    /// whether its game is in free roam in the current world.
    seats: BTreeMap<u64, (u64, bool)>,
}

impl Seen {
    /// Read the world, under its lock: the players from `list`, and the seats.
    pub(super) fn read(server: &Hub, lobby: &crate::app::Lobby, list: &mut PlayerList) -> Self {
        let seats = lobby
            .seats
            .iter()
            .filter(|(_, seat)| seat.left.is_none())
            .map(|(id, seat)| {
                let in_world = seat.loaded == Some(lobby.world_epoch);
                (id.get(), (seat.connection, in_world))
            })
            .collect();
        Self {
            players: list.changed(server, lobby),
            seats,
        }
    }

    /// Tell the host the players, when they changed, then which connection holds each seat and
    /// whether its game is in free roam in the current world.
    pub(super) fn tell(&mut self, host: &mut host::Host) {
        if let Some(players) = self.players.take() {
            host.players(players);
        }
        for (id, (connection, in_world)) in &self.seats {
            if *connection == 0 {
                continue;
            }
            host.connection(*id, *connection);
            host.in_world(*id, *in_world);
        }
    }

    /// Whether `connection` holds player `id`'s seat, and the seat has not left.
    pub(super) fn seated(&self, id: u64, connection: u64) -> bool {
        self.seats
            .get(&id)
            .is_some_and(|(held, _)| *held == connection)
    }
}

/// Carry out what the resources asked of the world, hand the push streams what the resources
/// sent, and log what failed in the scripts.
///
/// The host's step runs before the world's lock is taken, never under it: it runs scripts' hooks
/// and carries out their calls, which take the world's lock themselves (a profile call, a
/// vehicle's health); under the lock that is the thread waiting on itself, and every other
/// thread after it.
pub(super) fn apply(server: &Hub, host: &mut host::Host) {
    use host::WorldAction;
    let (mut moderation, mut confirmed) = (Vec::new(), Vec::new());
    let mut despawned = Vec::new();
    let (timing, mut decisions) = (server.blast_timing(), Decisions::default());
    let actions = host.outgoing();
    {
        let mut lobby = server.lock_world();
        for action in actions {
            match action {
                WorldAction::Moderate(command) => moderation.push(command),
                WorldAction::Enter {
                    player,
                    connection,
                    prepared,
                } => {
                    if enter(&mut lobby, player, connection, &prepared) {
                        decisions.extend(let_go(&mut lobby, player, Ended::Spawned));
                        confirmed.push((player, prepared));
                    }
                }
                WorldAction::Despawn(player) => {
                    lobby.despawned(PlayerId::new(player));
                    despawned.push(PlayerId::new(player));
                }
                WorldAction::Fight(resource, rule) => lobby.fight_rules.change(&resource, rule),
                WorldAction::Blast(resource, blast) => {
                    decisions.extend(lobby.blast_order(&resource, blast, timing));
                }
                WorldAction::Teleport(player, coords) => {
                    teleport(&mut lobby, player, coords, &mut decisions);
                }
            }
        }
    }
    server.dispatch(decisions);
    for player in despawned {
        server.observe_seat(player, Stage::Despawned);
    }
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
        server.observe_seat(PlayerId::new(player), Stage::Spawned);
        host.entered(player, &prepared);
    }
    host.flush();
    // Everything of this step ran: what failed in it is logged, once.
    host.log_errors();
}

/// The default death system (`crate::world::respawns`): the players whose wait is over are
/// spawned, the same way a resource spawns one. Once a turn, after its last [`apply`]: the
/// resources' own spawns end a wait first.
pub(super) fn respawn(server: &Hub, host: &mut host::Host) {
    if !server.world(|world| world.anyone_fallen()) {
        return;
    }
    let rule = server.respawn_rule();
    for (player, place) in server.world(|world| world.respawns_due(&rule, Instant::now())) {
        host.spawn(player.get(), place.position, place.heading);
    }
    host.flush();
}

/// A resource spawned or moved `player`: what they were fastened to lets them go.
fn let_go(lobby: &mut crate::app::Lobby, player: u64, ended: Ended) -> Decisions {
    lobby
        .detach_player(PlayerId::new(player), ended, Instant::now())
        .unwrap_or_default()
}

/// A resource's `player:Teleport`, when the movement check allows the place: a carry they are
/// in ends, and what they were fastened to lets them go.
fn teleport(
    lobby: &mut crate::app::Lobby,
    player: u64,
    coords: [f32; 3],
    decisions: &mut Decisions,
) {
    let Ok(pose) = romevi_session::Transform::new(coords, 0.0) else {
        return;
    };
    let id = PlayerId::new(player);
    let allowed = lobby
        .seats
        .get_mut(&id)
        .is_some_and(|seat| seat.motion.authorize_teleport(pose, Instant::now()));
    if !allowed {
        return;
    }
    if let Some(motion) = lobby
        .players
        .get_mut(&id)
        .and_then(|listed| listed.motion.as_mut())
    {
        motion.transform = Some(pose);
    }
    lobby.pose_changed();
    // Moved away: whoever carried them, or whom they carried, is let go.
    lobby.end_carry(id, crate::world::carries::Ended::Teleported, decisions);
    decisions.extend(let_go(lobby, player, Ended::Moved));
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
    let catalog = super::listing::Catalog {
        resources,
        categories,
        commands: host.runtime.commands(),
    };
    if let Ok(mut slot) = server.console.write() {
        *slot = catalog;
    }
}

/// The revisions a list of players is made at: the roster's (`World::revision`: joins, leaves,
/// seats taken back and freed), the poses' (`World::pose_revision`: poses, health and death)
/// and the permissions' (who is an admin). The same stamp, the same list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    roster: u64,
    poses: u64,
    permissions: u64,
}

/// The players the script thread last told the host of, by the stamp they were made at.
#[derive(Default)]
pub(super) struct PlayerList {
    made_at: Option<Stamp>,
    /// The permissions' count of changes (`Permissions::changes`), and what it and the world's
    /// `changes` were when the world was last read: while both are the same, nothing read then
    /// changed.
    read_at: Option<(Arc<AtomicU64>, u64, u64)>,
    /// The lists made so far: what the tests count.
    #[cfg(test)]
    pub(super) made: usize,
    /// The last list made: in the tests every list not made again is checked against a fresh one.
    #[cfg(test)]
    last: Vec<ScriptPlayer>,
}

impl PlayerList {
    /// Whether nothing read the last time the world was read has changed since: checked
    /// without the world's lock, which is taken again only when it did.
    pub(super) fn current(&self, server: &Hub) -> bool {
        self.read_at
            .as_ref()
            .is_some_and(|(permissions, world, permitted)| {
                server.world_changes.load(Ordering::Acquire) == *world
                    && permissions.load(Ordering::Acquire) == *permitted
            })
    }

    /// The players as resources see them, read under the world's lock: none while the world and
    /// the permissions kept the revisions of the list the host was last told.
    pub(super) fn changed(
        &mut self,
        server: &Hub,
        lobby: &crate::app::Lobby,
    ) -> Option<Vec<ScriptPlayer>> {
        let permissions = server.permissions.read().unwrap_or_else(|e| e.into_inner());
        // Under both locks: no change counted after this can be missed.
        let changes = permissions.changes();
        let permitted = changes.load(Ordering::Acquire);
        self.read_at = Some((changes, lobby.changes.load(Ordering::Acquire), permitted));
        let stamp = Stamp {
            roster: lobby.revision,
            poses: lobby.pose_revision,
            permissions: permissions.revision(),
        };
        if self.made_at == Some(stamp) {
            #[cfg(test)]
            assert_eq!(
                script_players(server, lobby, &permissions),
                self.last,
                "the players changed but not the revisions: a change that does not raise one"
            );
            return None;
        }
        let players = script_players(server, lobby, &permissions);
        self.made_at = Some(stamp);
        #[cfg(test)]
        {
            self.made += 1;
            self.last.clone_from(&players);
        }
        Some(players)
    }
}

/// The players as resources see them: every lobby player whose seat is held, in the lobby's
/// order.
pub(super) fn script_players(
    server: &Hub,
    lobby: &crate::app::Lobby,
    permissions: &romevi_script::ace::Permissions,
) -> Vec<ScriptPlayer> {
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
                admin: permissions
                    .member(&server.principals(*id, seat), romevi_script::ace::ADMINS),
                account: seat.account.clone(),
                health: combat.map(|_| seat.standing.health().0),
            })
        })
        .collect()
}
