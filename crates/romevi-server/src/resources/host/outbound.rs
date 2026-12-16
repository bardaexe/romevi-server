// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the scripts asked for, carried out: orders to games, actions for the world, failures
//! logged.

use super::{Host, MAX_PASSES, TELEPORT, WorldAction};
use crate::resources::players;
use romevi_script::Outbound;
use romevi_session::{
    packet::{self, ToClient},
    resource::Event,
};

impl Host {
    /// The frame step: runs what the resources produced since the last call, and returns what
    /// the world is asked to do (what `frame` and `moderate` queued meanwhile first).
    pub fn outgoing(&mut self) -> Vec<WorldAction> {
        for _ in 0..MAX_PASSES {
            self.ui_outgoing();
            let drained = self.runtime.drain();
            let orders = players::orders(&self.book);
            let changes = self.money_changes();
            if drained.is_empty() && orders.is_empty() && changes.is_empty() {
                break;
            }
            for (player, changed) in changes {
                players::money_changed(&mut self.runtime, player, &changed);
            }
            for (player, event) in orders {
                self.enqueue(player, event);
            }
            for item in drained {
                self.carry(item);
            }
        }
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
            Outbound::Teleport { player, coords } => {
                let [x, y, z] = coords;
                let queued = Event::new(TELEPORT, vec![serde_json::json!([x, y, z])])
                    .is_ok_and(|event| self.enqueue(player, event));
                if queued {
                    self.actions.push(WorldAction::Teleport(player, coords));
                } else {
                    warn!(
                        "script",
                        "SetEntityCoords({player}) did nothing: no player {player} is on the server"
                    );
                }
            }
            Outbound::Spawn {
                player,
                position,
                heading,
            } => self.spawn(player, position, heading),
            Outbound::Despawn { player } => {
                players::despawned(&self.book, player);
                self.entries.remove(player);
                self.actions.push(WorldAction::Despawn(player));
            }
            // What a resource sets in its stop handler is not taken.
            Outbound::Fight { resource, rule } => {
                if self.running(&resource) {
                    players::rule(&self.book, &resource, &rule);
                    self.actions.push(WorldAction::Fight(resource, rule));
                }
            }
            // An order is carried out even from a stopping resource; a rule is not taken.
            Outbound::Blast { resource, blast } => {
                let order = matches!(
                    blast,
                    romevi_script::Blast::Explode { .. } | romevi_script::Blast::Ignite { .. }
                );
                if order || self.running(&resource) {
                    self.actions.push(WorldAction::Blast(resource, blast));
                }
            }
            Outbound::NuiMessage {
                target,
                resource,
                data,
            } => {
                if self.has_page(&resource, "SendNUIMessage") {
                    self.send(target, &ToClient::NuiMessage { resource, data });
                }
            }
            Outbound::NuiFocus {
                target,
                resource,
                focus,
                cursor,
            } => {
                if self.has_page(&resource, "SetNuiFocus") {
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
            // The game looks a native up by its hash.
            Outbound::Native {
                target,
                id,
                hash,
                args,
                resource,
            } => self.send(
                target,
                &ToClient::Native {
                    id,
                    name: format!("0x{hash:016X}"),
                    args,
                    resource: Some(resource),
                },
            ),
            Outbound::NuiReply {
                player,
                id,
                status,
                body,
            } => {
                if let Ok(target) = i64::try_from(player) {
                    self.send(target, &ToClient::NuiReply { id, status, body });
                }
            }
            Outbound::Command {
                resource,
                line,
                player: None,
            } => self.resource_command(&resource, &line),
            // What a player typed into a page, run as that player.
            Outbound::Command {
                line,
                player: Some(player),
                ..
            } => {
                if self.players.contains_key(&player) {
                    self.player_command(player, &format!("/{line}"));
                }
            }
            Outbound::Reply { player, text, .. } => {
                if player == 0 || self.players.contains_key(&player) {
                    self.reply(player, &text);
                }
            }
            Outbound::Log { resource, message } => {
                info!("script", "{resource} · {message}");
                #[cfg(test)]
                self.printed.push((resource, message));
            }
            Outbound::Debug { resource, message } => {
                debug!("script", "{resource} · {message}");
            }
            Outbound::Define {
                target,
                resource,
                function,
            } => {
                if let Ok(target) = i64::try_from(target) {
                    self.send(target, &ToClient::Define { resource, function });
                }
            }
            Outbound::Forget { resource } => self.send(-1, &ToClient::Forget { resource }),
            Outbound::Run {
                player,
                resource,
                task,
                function,
                args,
            } => {
                let run = ToClient::Run {
                    resource,
                    task,
                    function,
                    args,
                };
                match i64::try_from(player) {
                    Ok(target) if run.encode().is_ok() => self.send(target, &run),
                    _ => self.runtime.function_failed(
                        player,
                        task,
                        &format!(
                            "the arguments are too large: at most {} KiB as JSON",
                            packet::MAX_PACKET / 1024
                        ),
                    ),
                }
            }
            Outbound::Send {
                player,
                resource,
                task,
                data,
            } => {
                if let Ok(target) = i64::try_from(player) {
                    self.send(
                        target,
                        &ToClient::Send {
                            resource,
                            task,
                            data,
                        },
                    );
                }
            }
            Outbound::Cancel {
                player,
                resource,
                task,
            } => {
                if let Ok(target) = i64::try_from(player) {
                    self.send(target, &ToClient::Cancel { resource, task });
                }
            }
            Outbound::Profile {
                player, id, fields, ..
            } => match self.world.as_ref().and_then(std::sync::Weak::upgrade) {
                Some(shared) => shared.profile_call(player, id, fields),
                None => {
                    self.runtime
                        .profile_result(player, id, &serde_json::Map::new());
                }
            },
        }
    }
}
