// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the resource service carries between the host and the world each turn: the players and
//! their connections in, the host's actions and pushes out, the console's catalog.

use super::{entry, host};
use crate::app::Hub;
use crate::app::restart::{Asker, RESTART_SERVER};
use crate::world::decisions::Decisions;
use crate::world::fastenings::Ended;
use romevi_guard_api::facts::Stage;
use romevi_script::ScriptPlayer;
use romevi_session::{PlayerId, Transform};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

/// Each seat whose connection has not ended, by player: the connection that holds it, and
/// whether its game is in free roam in the current world.
type Seats = BTreeMap<u64, (u64, bool)>;

/// What the script thread reads of the world for a turn or its requests, under one lock: the
/// players when they changed, and the seats held now.
pub(super) struct Seen {
    /// The players as resources see them, when they changed since the host was last told.
    players: Option<Listed>,
    seats: Arc<Seats>,
}

impl Seen {
    /// Read the world, under its lock: the players and the seats, from `list` what did not
    /// change since it was last read.
    pub(super) fn read(server: &Hub, lobby: &crate::app::Lobby, list: &mut PlayerList) -> Self {
        Self {
            players: list.changed(server, lobby),
            seats: list.seats(lobby),
        }
    }

    /// Tell the host the players, when they changed, then which connection holds each seat and
    /// whether its game is in free roam in the current world.
    pub(super) fn tell(&mut self, host: &mut host::Host) {
        if let Some(players) = self.players.take() {
            host.players(players.together());
        }
        for (id, (connection, in_world)) in self.seats.iter() {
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
    let (mut despawned, mut restarts) = (Vec::new(), Vec::new());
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
                WorldAction::Teleport(player, coords, heading) => {
                    teleport(&mut lobby, player, (coords, heading), &mut decisions);
                }
                WorldAction::RestartServer(resource) => restarts.push(resource),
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
    restart_asked(server, restarts);
    host.flush();
    // Everything of this step ran: what failed in it is logged, once.
    host.log_errors();
}

/// The restarts of the server resources asked for: started, or refused in the log. Never under
/// the world's lock.
fn restart_asked(server: &Hub, resources: Vec<String>) {
    for resource in resources {
        let asked = server.restart_program(Asker::Resource(&resource), Instant::now());
        if let Err(why) = asked {
            warn!(
                "command",
                "{resource} ran Command.Run(\"{RESTART_SERVER}\"), refused: {why}"
            );
        }
    }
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

/// A resource's `player:SetPosition`, when the movement check allows the place: a carry they are
/// in ends, and what they were fastened to lets them go. They face `heading` (radians) when the
/// resource gave one, else the way the server last saw them face.
pub(super) fn teleport(
    lobby: &mut crate::app::Lobby,
    player: u64,
    (coords, heading): ([f32; 3], Option<f32>),
    decisions: &mut Decisions,
) {
    let id = PlayerId::new(player);
    let heading = heading.unwrap_or_else(|| last_heading(lobby, id));
    let Ok(pose) = romevi_session::Transform::new(coords, heading) else {
        return;
    };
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

/// Which way player `id` faced in the pose the server last accepted, in radians; north before
/// it has one.
fn last_heading(lobby: &crate::app::Lobby, id: PlayerId) -> f32 {
    lobby
        .players
        .get(&id)
        .and_then(|listed| listed.motion.as_ref())
        .and_then(|motion| motion.transform)
        .map_or(0.0, |pose| pose.heading())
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

impl Stamp {
    /// Whether who the players are (all but where and how they stand) is the same at `other`.
    fn same_players(self, other: Self) -> bool {
        (self.roster, self.permissions) == (other.roster, other.permissions)
    }
}

/// The players as they were read under the world's lock: who they are, and how each stands.
/// Put together after the lock is let go.
pub(in crate::resources) struct Listed {
    who: Arc<[ScriptPlayer]>,
    /// One for each of `who`, in the same order.
    standing: Vec<Standing>,
}

impl Listed {
    /// The list the resources see.
    pub(in crate::resources) fn together(self) -> Vec<ScriptPlayer> {
        let pairs = self.who.iter().zip(self.standing);
        pairs
            .map(|(who, standing)| ScriptPlayer {
                coords: standing.coords,
                dead: standing.dead,
                health: standing.health,
                ..who.clone()
            })
            .collect()
    }
}

/// Where a player is, whether they are dead, and their health: what changes with every sync.
#[derive(Clone, Copy, Debug, Default)]
struct Standing {
    coords: Option<[f32; 3]>,
    dead: Option<bool>,
    health: Option<f32>,
}

impl Standing {
    /// How the player of `seat`, last seen in `pose`, stands.
    fn of(seat: &crate::app::Seat, pose: Option<Transform>) -> Self {
        let combat = pose.and_then(Transform::combat);
        Self {
            coords: pose.map(Transform::position),
            dead: pose.map(|pose| {
                seat.standing.dead()
                    || pose.action().has(romevi_session::action::DEAD)
                    || combat.is_some_and(|combat| combat.health == 0)
            }),
            health: combat.map(|_| seat.standing.health().0),
        }
    }
}

/// The players the script thread last told the host of, by the stamp they were made at.
#[derive(Default)]
pub(super) struct PlayerList {
    made_at: Option<Stamp>,
    /// Who the players are, made again only when the roster or the permissions changed: with
    /// thousands of players their names and rights are not looked up a hundred times a second.
    who: Option<Arc<[ScriptPlayer]>>,
    /// The seats held, and the revisions they were read at (the roster's and the seats').
    seats: Option<((u64, u64), Arc<Seats>)>,
    /// The permissions' count of changes (`Permissions::changes`), and what it and the world's
    /// `changes` were when the world was last read: while both are the same, nothing read then
    /// changed.
    read_at: Option<(Arc<AtomicU64>, u64, u64)>,
    /// The lists made so far, and how often who the players are was: what the tests count.
    #[cfg(test)]
    pub(super) made: usize,
    #[cfg(test)]
    pub(super) looked_up: usize,
}

impl PlayerList {
    /// Whether nothing read the last time the world was read has changed since: checked
    /// without the world's lock, which is taken again only when it did.
    pub(super) fn current(&self, server: &Hub) -> bool {
        self.read_at
            .as_ref()
            .is_some_and(|(permissions, world, permitted)| {
                server.counts.changes.load(Ordering::Acquire) == *world
                    && permissions.load(Ordering::Acquire) == *permitted
            })
    }

    /// The players as resources see them, read under the world's lock: none while the world and
    /// the permissions kept the revisions of the list the host was last told.
    pub(super) fn changed(&mut self, server: &Hub, lobby: &crate::app::Lobby) -> Option<Listed> {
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
        let before = self.made_at.replace(stamp);
        if before.is_none_or(|before| !stamp.same_players(before)) {
            self.who = None;
        }
        let who = Arc::clone(self.who.get_or_insert_with(|| {
            #[cfg(test)]
            {
                self.looked_up += 1;
            }
            script_players(server, lobby, &permissions).into()
        }));
        #[cfg(test)]
        assert_eq!(
            Listed {
                who: Arc::clone(&who),
                standing: standing(lobby),
            }
            .together(),
            script_players(server, lobby, &permissions),
            "the players changed but not the revisions: a change that does not raise one"
        );
        if before == Some(stamp) {
            return None;
        }
        #[cfg(test)]
        {
            self.made += 1;
        }
        Some(Listed {
            who,
            standing: standing(lobby),
        })
    }

    /// The seats held now, read under the world's lock; the same ones while none changed.
    fn seats(&mut self, lobby: &crate::app::Lobby) -> Arc<Seats> {
        let revisions = (lobby.revision, lobby.seats_revision);
        if let Some((read_at, seats)) = &self.seats
            && *read_at == revisions
        {
            return Arc::clone(seats);
        }
        let seats: Arc<Seats> = Arc::new(
            held(lobby)
                .map(|(id, seat, _)| {
                    let in_world = seat.loaded == Some(lobby.world_epoch);
                    (id.get(), (seat.connection, in_world))
                })
                .collect(),
        );
        self.seats = Some((revisions, Arc::clone(&seats)));
        seats
    }
}

/// Every player whose seat is held, in the lobby's order. The two tables have the same keys, so
/// they are walked side by side and nothing is looked up.
fn held(
    lobby: &crate::app::Lobby,
) -> impl Iterator<Item = (PlayerId, &crate::app::Seat, &romevi_session::Player)> {
    let mut players = lobby.players.iter().peekable();
    lobby
        .seats
        .iter()
        .filter_map(move |(id, seat)| {
            while players.next_if(|(player, _)| *player < id).is_some() {}
            let (_, player) = players.next_if(|(player, _)| *player == id)?;
            Some((*id, seat, player))
        })
        .filter(|(_, seat, _)| seat.left.is_none())
}

/// How every player whose seat is held stands, in the lobby's order.
fn standing(lobby: &crate::app::Lobby) -> Vec<Standing> {
    held(lobby)
        .map(|(_, seat, player)| {
            Standing::of(seat, player.motion.and_then(|motion| motion.transform))
        })
        .collect()
}

/// The players as resources see them: every lobby player whose seat is held, in the lobby's
/// order.
pub(super) fn script_players(
    server: &Hub,
    lobby: &crate::app::Lobby,
    permissions: &romevi_script::ace::Permissions,
) -> Vec<ScriptPlayer> {
    held(lobby)
        .map(|(id, seat, listed)| {
            let pose = listed.motion.and_then(|motion| motion.transform);
            let standing = Standing::of(seat, pose);
            ScriptPlayer {
                id: id.get(),
                name: listed.name.clone(),
                identifier: seat.profile.map(|profile| format!("romevi:{profile}")),
                coords: standing.coords,
                dead: standing.dead,
                admin: permissions.member(&server.principals(id, seat), romevi_script::ace::ADMINS),
                account: seat.account.clone(),
                health: standing.health,
            }
        })
        .collect()
}
