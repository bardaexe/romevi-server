// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players as the resources see them: who is here and on which connection, the events
//! waiting for each game, a spawn confirmed, a player dropped, their money.

use super::{Host, WorldAction};
use crate::identity::moderation;
use crate::resources::{
    api::{player, voice, worldevent},
    entry,
};
use crate::world::departures::Departure;
use romevi_script::ScriptPlayer;
use romevi_session::PlayerId;
use romevi_session::order::{Order, SpawnTaken};
use romevi_session::resource::{self, Event};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::Instant,
};

impl Host {
    /// The players now on the server, as resources see them: those who left are heard
    /// leaving, those who came are heard joining.
    pub fn players(&mut self, players: Vec<ScriptPlayer>) {
        // Made once: the runtime and every resource share it.
        let players: Arc<[ScriptPlayer]> = players.into();
        let now: BTreeMap<u64, ScriptPlayer> = players
            .iter()
            .map(|player| (player.id, player.clone()))
            .collect();
        let leaving: Vec<u64> = self
            .players
            .keys()
            .filter(|id| !now.contains_key(id))
            .copied()
            .collect();
        if !leaving.is_empty() {
            // While the resources still know them.
            {
                let mut state = crate::resources::gameui::lock(&self.ui);
                for id in &leaving {
                    state.registry.left(*id);
                }
            }
            self.ui_outgoing();
        }
        self.runtime.share_players(players);
        for id in leaving {
            crate::resources::api::phone::lock(&self.phones).left(id);
            self.runtime.player_left(id);
            voice::left(self.world.as_ref(), id);
            self.reports.remove(&id);
            // Before the book forgets them: what waited for their game ends as gone.
            self.looks_gone(id, true);
            self.forget_assets(id);
            let reason = player::left(&self.book, id, self.departure(id));
            self.screens_left(id);
            if let Some(player) = self.players.get(&id).cloned() {
                player::departed(&self.book, &player, Instant::now());
                player::leaving(&mut self.runtime, &player, reason);
            }
            self.queues.remove(&id);
            self.drop_waiting(id);
            self.entries.remove(id);
            self.connections.remove(&id);
            self.asks_gone(id);
            self.listeners.remove(&id);
            self.signed_out(id);
            self.in_world.remove(&id);
        }
        let joining: Vec<u64> = now
            .keys()
            .filter(|id| !self.players.contains_key(id))
            .copied()
            .collect();
        // Before the joining handlers run: one may run in-game functions for the player.
        self.players = now;
        for id in joining {
            self.joins(id);
        }
    }

    /// Player `id` is on the server now: what is kept for them, then the resources hear it.
    fn joins(&mut self, id: u64) {
        self.queues.insert(id, VecDeque::new());
        self.sky_joined(id);
        // Their saved data is there before any resource hears them join.
        let account = self.players.get(&id).and_then(|p| p.account.clone());
        player::data::joined(&self.book, self.world.as_ref(), id, account.as_deref());
        player::attributes::joined(&self.book, self.world.as_ref(), id, account.as_deref());
        let name = self.name(id);
        crate::resources::api::phone::lock(&self.phones).joined(id, &name);
        self.runtime.player_joined(id);
        self.look_joined(id);
        // How the wait that let them in ended, if a resource held them: just before.
        if let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) {
            crate::resources::api::arrival::joined(&mut self.runtime, &shared, id);
        }
        player::joining(&mut self.runtime, id);
    }

    /// How player `id`'s seat ended, when the world knows.
    fn departure(&self, id: u64) -> Option<Departure> {
        let hub = self.world.as_ref()?.upgrade()?;
        hub.world(|world| world.take_departure(PlayerId::new(id)))
    }

    /// What waits for player `id`'s game beside its orders is dropped.
    fn drop_waiting(&mut self, id: u64) {
        self.answers.remove(&id);
        self.packets.remove(&id);
        self.pushes.remove(&id);
    }

    /// Connection `connection` holds player `source`'s seat. Another than the one before: the
    /// player's game reconnected, and what waited for the old one is dropped.
    pub fn connection(&mut self, source: u64, connection: u64) {
        let before = self.connections.insert(source, connection);
        if before.is_none_or(|before| before == connection) {
            return;
        }
        debug!(
            "resource",
            "player {source}'s game reconnected: what waited for the old one is dropped"
        );
        self.entries.remove(source);
        self.in_world.remove(&source);
        if let Some(queue) = self.queues.get_mut(&source) {
            queue.clear();
        }
        self.drop_waiting(source);
        self.reports.remove(&source);
        // The runs of its in-game functions are void.
        self.runtime.player_left(source);
        self.runs_void(source);
        player::reconnected(&self.book, source);
        player::screens::left(&self.book, source);
        self.sky_joined(source);
        self.looks_gone(source, false);
        crate::resources::gameui::lock(&self.ui)
            .registry
            .reconnected(source);
        crate::resources::api::phone::lock(&self.phones).reconnected(source);
        if let Some(player) = self.players.get(&source).cloned() {
            player::leaving(&mut self.runtime, &player, "reconnected");
            self.runtime.player_joined(source);
            player::joining(&mut self.runtime, source);
        }
    }

    /// Whether `source`'s game is in free roam in the server's world (its seat's report). A spawn
    /// ordered before it was waits until then.
    pub fn in_world(&mut self, source: u64, loaded: bool) {
        if !loaded {
            self.in_world.remove(&source);
            return;
        }
        if !self.in_world.insert(source) {
            return;
        }
        self.unspawned.entered(source, Instant::now());
        self.look_entered(source, Instant::now());
        if self.spawn_waits(source) {
            debug!(
                "player",
                "{} · #{source} is in free roam: the spawn waits for their look or a resource's hold",
                self.name(source)
            );
            return;
        }
        if let Some(order) = self.entries.send(source, Instant::now()) {
            debug!(
                "player",
                "{} · #{source} is in free roam: the spawn that waited is sent",
                self.name(source)
            );
            self.enqueue(source, order);
        }
    }

    /// The player's name, for the console.
    pub(super) fn name(&self, id: u64) -> String {
        self.players
            .get(&id)
            .map_or_else(|| format!("player {id}"), |player| player.name.clone())
    }

    /// Queue `order` for player `id`'s game. A full queue loses its oldest order, said on the
    /// console. False when the player has no queue (not on the server).
    pub(super) fn enqueue(&mut self, id: u64, order: Order) -> bool {
        let Some(queue) = self.queues.get_mut(&id) else {
            return false;
        };
        if queue.len() == resource::MAX_PENDING
            && let Some(dropped) = queue.pop_front()
        {
            warn!(
                "event",
                "player {id}'s order queue is full; the oldest order ({}) was dropped",
                dropped.name()
            );
        }
        queue.push_back(order.clone());
        self.told_order(id, &order);
        true
    }

    /// The world took player `source`'s confirmed spawn: their game and the resources hear it.
    pub fn entered(&mut self, source: u64, prepared: &entry::Prepared) {
        let Some(event) = self.entries.confirm(source, prepared) else {
            return;
        };
        let [x, y, z] = prepared.pose().position();
        info!(
            "player",
            "{} spawned at {x:.1}, {y:.1}, {z:.1} · #{source}",
            self.name(source)
        );
        player::spawned(&self.book, source);
        player::sky::with_skies(&self.book, |skies| skies.spawned(source, Instant::now()));
        let taken = Order::SpawnTaken(SpawnTaken {
            token: prepared.token().to_owned(),
        });
        self.enqueue(source, taken);
        // The armour is the server's: their game is given it again.
        if let Some(armour) = self.spawn_armour(source) {
            self.enqueue(source, armour);
        }
        self.lifecycle(&event, source);
    }

    /// The order that gives player `id`'s game their armour again after a spawn, from the
    /// world; none without a world or armour.
    fn spawn_armour(&self, id: u64) -> Option<Order> {
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade)?;
        shared.world(|world| world.spawn_armour(PlayerId::new(id)))
    }

    /// Whether a resource hears the streets' proposals.
    pub fn street_heard(&self) -> bool {
        player::street_heard(&self.runtime)
    }

    /// Put one street proposal of `player`'s game to the resources; whether one refused it.
    pub fn street(&mut self, event: &Event, player: u64) -> bool {
        player::street(&mut self.runtime, event, player)
    }

    /// What the server tells resources about `source`, as the API's hooks.
    pub fn lifecycle(&mut self, event: &Event, source: u64) {
        player::fire(&mut self.runtime, &self.book, event, source);
    }

    /// `player:Kick`: the player is removed (kicked) for `reason`.
    pub(super) fn drop_player(&mut self, player: u64, reason: &str) {
        let Some(connection) = self
            .connections
            .get(&player)
            .copied()
            .filter(|connection| *connection != 0)
        else {
            warn!(
                "script",
                "player:Kick did nothing: no player {player} is connected"
            );
            return;
        };
        let text = if reason.is_empty() {
            "Removed by a server resource."
        } else {
            reason
        };
        let Some(reason) = crate::store::bans::Reason::parse(text) else {
            warn!(
                "script",
                "a resource tried to drop a player with an invalid reason"
            );
            return;
        };
        player::kicked(&self.book, player);
        self.actions
            .push(WorldAction::Moderate(moderation::Command {
                source: 0,
                connection: 0,
                action: moderation::Action::Remove {
                    target: player,
                    connection,
                    removal: moderation::Removal::Kick,
                    reason,
                    length: None,
                },
            }));
    }

    /// `player:Spawn`: the player is out of the world until their game confirms the place,
    /// which it is sent once it is in free roam.
    pub(in crate::resources) fn spawn(&mut self, player: u64, position: [f32; 3], heading: f32) {
        let returns = self.put_back(player);
        self.actions.push(WorldAction::Despawn(player));
        player::out_of_world(&self.book, player, false);
        let (position, heading) = returns.unwrap_or((position, heading));
        let Some(spawn) = entry::pose(position, heading) else {
            warn!(
                "script",
                "spawn refused: player {player} is not placed on the map"
            );
            return;
        };
        if !self.queues.contains_key(&player) {
            warn!(
                "script",
                "spawn refused: no player {player} is on the server"
            );
            return;
        }
        if let Err(error) = self.entries.prepare(player, spawn) {
            warn!("script", "spawn refused: {}", error.code());
            return;
        }
        player::out_of_world(&self.book, player, true);
        let [x, y, z] = position;
        let name = self.name(player);
        if !self.in_world.contains(&player) {
            info!(
                "player",
                "{name} spawn ordered at {x:.1}, {y:.1}, {z:.1} · sent once in free roam · #{player}"
            );
            return;
        }
        if self.spawn_waits(player) {
            info!(
                "player",
                "{name} spawn ordered at {x:.1}, {y:.1}, {z:.1} · sent once their look is made and no resource holds it · #{player}"
            );
            return;
        }
        if let Some(order) = self.entries.send(player, Instant::now()) {
            info!(
                "player",
                "{name} spawn ordered at {x:.1}, {y:.1}, {z:.1} · #{player}"
            );
            self.enqueue(player, order);
        }
    }

    /// Where player `player` stands again after their game lost its connection, when this spawn is the
    /// first since: where they were, whatever place the resource has for who joins.
    fn put_back(&self, player: u64) -> Option<([f32; 3], f32)> {
        let shared = self.world.as_ref().and_then(std::sync::Weak::upgrade)?;
        let id = PlayerId::new(player);
        let place = shared.world(|world| world.put_back(id, Instant::now()))?;
        let name = self.name(player);
        info!(
            "player",
            "{name} came back: the spawn puts them where they were · #{player}"
        );
        Some((place.position, place.heading))
    }

    /// The balances that changed since the last turn, each with the player of its account. A
    /// change to an account nobody here plays is not heard.
    pub(super) fn money_changes(&self) -> Vec<(u64, crate::world::money::Changed)> {
        let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) else {
            return Vec::new();
        };
        shared
            .money()
            .take_changed()
            .into_iter()
            .filter_map(|changed| {
                let player = self
                    .players
                    .values()
                    .find(|p| p.account.as_deref() == Some(changed.account.as_str()))?;
                Some((player.id, changed))
            })
            .collect()
    }

    /// Put damage to a player to the resources (`Player.OnDamaged`): whether they allowed it.
    /// Damage to a player gone or dead is not put to them, and hurts nobody.
    pub(in crate::resources) fn harm_allowed(
        &mut self,
        server: &crate::app::Hub,
        harm: &crate::world::decisions::Harm,
    ) -> bool {
        let Some((victim, hit)) = server.world(|world| world.harm_asked(harm)) else {
            return true;
        };
        player::damage_asked(&mut self.runtime, victim, hit)
    }

    /// Put a change a player's game made to its own money to the resources
    /// (`Player.OnMoneyChanging`, once for each balance it changes): what they said.
    /// One the server would refuse anyway is not put to them.
    pub(in crate::resources) fn money_asked(
        &mut self,
        proposal: &crate::world::money::Proposal,
    ) -> crate::world::money::Answer {
        if self.screen_refuses(proposal) {
            return crate::world::money::Answer::REFUSED;
        }
        let Some(shared) = self.world.as_ref().and_then(std::sync::Weak::upgrade) else {
            return crate::world::money::Answer::SILENT;
        };
        let start = shared.money_settings().start;
        let Ok(old) = shared.money().seen(&proposal.account, start) else {
            return crate::world::money::Answer::SILENT;
        };
        let Ok(new) = proposal.change.apply(old) else {
            return crate::world::money::Answer::SILENT;
        };
        let gained = proposal
            .event
            .and_then(|gained| Some((shared.event_named(gained.event)?, gained.total)));
        if let (Some((event, total)), crate::world::money::Change::Add(_, amount)) =
            (&gained, proposal.change)
            && !worldevent::rewarding(&mut self.runtime, event, proposal.player, (amount, *total))
        {
            return crate::world::money::Answer::REFUSED;
        }
        let event = gained.map(|(event, _)| event);
        player::money_asked(&mut self.runtime, proposal, (old, new), event.as_ref())
    }

    /// The answer to a command: the console logs it; resources show a player theirs
    /// (`Command.OnReply`).
    pub(in crate::resources) fn reply(&mut self, player: u64, text: &str) {
        if player == 0 {
            info!("admin", "{text}");
        } else {
            player::reply(&mut self.runtime, player, text);
        }
    }
}
