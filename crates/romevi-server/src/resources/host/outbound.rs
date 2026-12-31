// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the scripts asked for, carried out: orders to games, actions for the world, failures
//! logged.

use super::{Host, MAX_PASSES, WorldAction};
use crate::resources::api::{entity, personalvehicle, player};
use romevi_script::Outbound;
use romevi_session::{
    order::{Order, Teleport},
    packet::{self, ToClient},
};

impl Host {
    /// The frame step: runs what the resources produced since the last call, and returns what
    /// the world is asked to do (what `frame` and `moderate` queued meanwhile first).
    pub fn outgoing(&mut self) -> Vec<WorldAction> {
        // Taken out while `carry` borrows the host, and put back with its memory.
        let mut drained = std::mem::take(&mut self.drained);
        for _ in 0..MAX_PASSES {
            self.ui_outgoing();
            self.marks_outgoing();
            self.particles_outgoing();
            self.runtime.drain_into(&mut drained);
            let orders = player::orders(&self.book);
            let changes = self.money_changes();
            let data = player::data::changes(&self.book);
            let entity_data = entity::data::changes(&self.entity_data);
            let phoned = self.phone_outgoing();
            let driven = personalvehicle::outgoing(&mut self.runtime, self.world.as_ref());
            let screened = self.screens_outgoing();
            let skied = self.sky_outgoing();
            if drained.is_empty()
                && orders.is_empty()
                && changes.is_empty()
                && data.is_empty()
                && entity_data.is_empty()
                && !phoned
                && !driven
                && !screened
                && !skied
            {
                break;
            }
            for (player, changed) in changes {
                player::money_changed(&mut self.runtime, player, &changed);
            }
            for change in &data {
                player::data::changed(&mut self.runtime, change);
            }
            for change in &entity_data {
                entity::data::changed(&mut self.runtime, change);
            }
            for (player, event) in orders {
                self.enqueue(player, event);
            }
            for item in drained.drain(..) {
                self.carry(item);
            }
        }
        self.drained = drained;
        // A resource let go of a spawn hold.
        self.send_released(std::time::Instant::now());
        // The runtime's errors stay for whoever consumes them: the service logs them once its
        // turn is done (`log_errors`), `try_resources` reports them.
        for hook in self.runtime.hooks() {
            match hook.kind {
                romevi_script::HookKind::Command => {
                    debug!("hook", "{} registered command {}", hook.resource, hook.name)
                }
            }
        }
        self.publish_presence();
        self.publish_pages();
        self.publish_assets();
        self.publish_wishes();
        std::mem::take(&mut self.actions)
    }

    /// Logs the runtime's errors and clears them: the resource service's turn consumed them.
    pub(in crate::resources) fn log_errors(&mut self) {
        for error in self.runtime.errors.drain(..) {
            error!("script", "{error}");
        }
    }

    /// Carry out one thing a resource asked for.
    pub(super) fn carry(&mut self, item: Outbound) {
        match item {
            Outbound::Drop { player, reason } => self.drop_player(player, &reason),
            Outbound::Teleport {
                player,
                coords,
                heading,
            } => self.teleport(player, coords, heading),
            Outbound::Spawn {
                player,
                position,
                heading,
            } => self.spawn(player, position, heading),
            Outbound::Despawn { player } => self.despawn(player),
            Outbound::Fight { resource, rule } => self.fight_rule(resource, rule),
            Outbound::Blast { resource, blast } => self.blast(resource, blast),
            Outbound::NuiMessage {
                target,
                resource,
                data,
            } => self.nui_message(target, resource, data),
            Outbound::NuiFocus {
                target,
                resource,
                focus,
                cursor,
            } => self.nui_focus(target, resource, focus, cursor),
            Outbound::Native {
                target,
                id,
                hash,
                args,
                resource,
            } => self.native(target, id, hash, args, resource),
            Outbound::NuiReply {
                resource,
                player,
                id,
                status,
                body,
            } => {
                let reply = ToClient::NuiReply { id, status, body };
                self.send_to_player(&resource, player, &reply);
            }
            Outbound::Command {
                resource,
                line,
                player: None,
            } => self.resource_command(&resource, &line),
            Outbound::Command {
                resource,
                line,
                player: Some(player),
            } => self.typed_in_page(&resource, player, &line),
            Outbound::Reply { player, text, .. } => self.reply_to(player, &text),
            Outbound::Log { resource, message } => self.log(resource, message),
            Outbound::Debug { resource, message } => debug!("script", "{resource} · {message}"),
            Outbound::Define {
                target,
                resource,
                function,
                compatible,
            } => self.define(target, resource, function, compatible),
            Outbound::Forget { resource } => {
                self.send(-1, &ToClient::Forget { resource });
            }
            Outbound::Run {
                player,
                resource,
                task,
                function,
                args,
            } => self.run(player, resource, task, function, args),
            Outbound::Send {
                player,
                resource,
                task,
                data,
            } => {
                let send = ToClient::Send {
                    resource: resource.clone(),
                    task,
                    data,
                };
                self.send_to_player(&resource, player, &send);
            }
            Outbound::Cancel {
                player,
                resource,
                task,
            } => {
                self.run_over(player, task);
                let cancel = ToClient::Cancel {
                    resource: resource.clone(),
                    task,
                };
                self.send_to_player(&resource, player, &cancel);
            }
            Outbound::Profile {
                player, id, fields, ..
            } => self.profile(player, id, fields),
            Outbound::Photo {
                player,
                id,
                width,
                camera,
                ..
            } => self.photo(player, id, width, camera),
            Outbound::Record {
                player,
                id,
                resource,
                name,
                video,
                sound,
            } => self.record((player, id), resource, name, (video, sound)),
            Outbound::RecordStop { id, resource } => self.record_stop(&resource, id),
        }
    }

    /// In-game function `function` of `resource` to player `target`'s game.
    fn define(
        &mut self,
        target: u64,
        resource: String,
        function: romevi_session::packet::Function,
        compatible: bool,
    ) {
        self.told_function(&resource, &function);
        let define = ToClient::Define {
            resource: resource.clone(),
            function,
            compatible,
        };
        self.send_to_player(&resource, target, &define);
    }

    /// `packet` of `resource` to player `player`'s game (none to a number no game can have).
    fn send_to_player(&mut self, resource: &str, player: u64, packet: &ToClient) {
        if let Ok(target) = i64::try_from(player) {
            self.send_for(resource, target, packet);
        }
    }

    /// A player moved by a script, turned `heading` (radians) when it gave one: their game told,
    /// and the world.
    fn teleport(&mut self, player: u64, coords: [f32; 3], heading: Option<f32>) {
        let order = Order::Teleport(Teleport {
            position: coords,
            heading,
        });
        if self.enqueue(player, order) {
            self.actions
                .push(WorldAction::Teleport(player, coords, heading));
        } else {
            warn!(
                "script",
                "player:SetPosition did nothing: no player {player} is on the server"
            );
        }
    }

    /// A player taken out of the world by a script.
    fn despawn(&mut self, player: u64) {
        player::out_of_world(&self.book, player, false);
        self.entries.remove(player);
        self.actions.push(WorldAction::Despawn(player));
    }

    /// A resource's fight rule. What a resource sets in its stop handler is not taken.
    fn fight_rule(&mut self, resource: String, rule: romevi_script::FightRule) {
        if self.running(&resource) {
            player::rule(&self.book, &resource, &rule);
            self.actions.push(WorldAction::Fight(resource, rule));
        }
    }

    /// A blast order or rule. An order is carried out even from a stopping resource; a rule is
    /// not taken.
    fn blast(&mut self, resource: String, blast: romevi_script::Blast) {
        let order = matches!(
            blast,
            romevi_script::Blast::Explode { .. } | romevi_script::Blast::Ignite { .. }
        );
        if order || self.running(&resource) {
            self.actions.push(WorldAction::Blast(resource, blast));
        }
    }

    /// A message to a resource's page.
    fn nui_message(&mut self, target: i64, resource: String, data: serde_json::Value) {
        if self.has_page(&resource, "Nui.Send") {
            let message = ToClient::NuiMessage {
                resource: resource.clone(),
                data,
            };
            self.send_for(&resource, target, &message);
        }
    }

    /// A resource's page given or denied the keyboard and the cursor.
    fn nui_focus(&mut self, target: i64, resource: String, focus: bool, cursor: bool) {
        if self.has_page(&resource, "Nui.SetFocus") {
            self.send(
                target,
                &ToClient::NuiFocus {
                    resource,
                    focus,
                    cursor,
                },
            );
        }
    }

    /// A native for a game to call. The game looks a native up by its hash.
    fn native(
        &mut self,
        target: i64,
        id: u64,
        hash: u64,
        args: Vec<serde_json::Value>,
        resource: String,
    ) {
        self.told_native(target, hash);
        let native = ToClient::Native {
            id,
            name: format!("0x{hash:016X}"),
            args,
            resource: Some(resource.clone()),
        };
        self.send_for(&resource, target, &native);
    }

    /// A reply to the console (player 0) or to a player still on the server.
    fn reply_to(&mut self, player: u64, text: &str) {
        if player == 0 || self.players.contains_key(&player) {
            self.reply(player, text);
        }
    }

    /// A resource's line for the log.
    fn log(&mut self, resource: String, message: String) {
        info!("script", "{resource} · {message}");
        #[cfg(test)]
        self.printed.push((resource, message));
    }

    /// An in-game function to run in a player's game; arguments too large for a packet fail it
    /// at once.
    fn run(
        &mut self,
        player: u64,
        resource: String,
        task: u64,
        function: String,
        args: Vec<serde_json::Value>,
    ) {
        let ran = (resource.clone(), function.clone());
        let run = ToClient::Run {
            resource,
            task,
            function,
            args,
        };
        match (i64::try_from(player), run.encode()) {
            (Ok(target), Ok(bytes)) => {
                self.told_run(player, task, (&ran.0, &ran.1));
                let bytes = self.send_encoded(target, &bytes);
                self.runtime.count_sent(&ran.0, bytes);
            }
            _ => self.runtime.function_failed(
                player,
                task,
                &format!(
                    "the arguments are too large: at most {} KiB as JSON",
                    packet::MAX_PACKET / BYTES_IN_KIB
                ),
            ),
        }
    }

    /// A profile call, through the portal; without a server, answered empty at once.
    fn profile(&mut self, player: u64, id: u64, fields: Vec<String>) {
        match self.world.as_ref().and_then(std::sync::Weak::upgrade) {
            Some(shared) => shared.profile_call(player, id, fields),
            None => {
                self.runtime
                    .profile_result(player, id, &serde_json::Map::new());
            }
        }
    }
}

/// Bytes in a KiB, for the size limits a script is told.
const BYTES_IN_KIB: usize = 1024;
