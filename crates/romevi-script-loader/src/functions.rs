// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! In-game functions in this game: the server's `fn.*` packets, run by the trusted local Lua
//! runtime in the game's script tick (one runtime for the game, whichever thread ticks),
//! whatever else the server runs. The runtime is loaded with
//! the first packet; a game that cannot load it fails each run at once, so the server's script
//! is told.
use crate::{Callback, Error, NativeBridge, Output, Plugin};
use romevi_session::packet::{Keys, Page, ToClient, ToServer};
use std::time::Instant;

/// What one turn of the runtime has to say.
#[derive(Debug, Default)]
pub struct Turn {
    /// For the server.
    pub packets: Vec<ToServer>,
    /// For the resources' pages in this game.
    pub pages: Vec<Page>,
    pub errors: Vec<String>,
}

impl Turn {
    /// Take in what the runtime answered.
    pub(crate) fn absorb(&mut self, result: Result<Output, Error>) {
        match result {
            Ok(output) => {
                self.packets.extend(output.packets);
                self.pages.extend(output.pages);
                self.errors.extend(output.errors);
                for log in output.logs {
                    crate::log(&log.resource, &log.message);
                }
            }
            Err(error) => self.errors.push(error.to_string()),
        }
        self.errors.truncate(64);
    }
}

#[derive(Default)]
pub struct Functions {
    plugin: Option<Plugin>,
    /// Why the runtime could not be loaded.
    refused: Option<String>,
    started: Option<Instant>,
}

impl Functions {
    /// No runtime yet: it is loaded with the first packet.
    pub const fn new() -> Self {
        Self {
            plugin: None,
            refused: None,
            started: None,
        }
    }

    /// One frame: hand over what the server sent and what the pages called, then run.
    pub fn turn(
        &mut self,
        bridge: Option<NativeBridge>,
        packets: Vec<ToClient>,
        callbacks: Vec<Callback>,
        keys: &Keys,
    ) -> Turn {
        let mut turn = Turn::default();
        if self.plugin.is_none() && self.refused.is_none() && !packets.is_empty() {
            match crate::load_local(bridge) {
                Ok(plugin) => {
                    self.plugin = Some(plugin);
                    self.started = Some(Instant::now());
                }
                Err(error) => {
                    turn.errors
                        .push(format!("in-game functions cannot run here: {error}"));
                    self.refused = Some(error);
                }
            }
        }
        let Some(plugin) = &mut self.plugin else {
            let why = self
                .refused
                .as_deref()
                .unwrap_or("the Lua runtime is not loaded");
            for packet in packets {
                if let ToClient::Run { task, .. } = packet {
                    turn.packets.push(ToServer::Failed {
                        task,
                        error: format!("this game cannot run in-game functions: {why}"),
                    });
                }
            }
            for callback in callbacks {
                turn.pages.push(Page::Reply {
                    id: callback.id,
                    status: 503,
                    body: serde_json::json!({"error": "the game's Lua runtime is not loaded"}),
                });
            }
            return turn;
        };
        for packet in packets {
            let result = match &packet {
                ToClient::Define { resource, function } => plugin.define(resource, function),
                ToClient::Forget { resource } => plugin.forget(resource),
                ToClient::Run {
                    resource,
                    task,
                    function,
                    args,
                } => plugin.run(resource, *task, function, args),
                ToClient::Send {
                    resource,
                    task,
                    data,
                } => plugin.send(resource, *task, data),
                ToClient::Cancel { resource, task } => plugin.cancel(resource, *task),
                _ => continue,
            };
            // A run the runtime could not take is answered all the same.
            if let (Err(error), ToClient::Run { task, .. }) = (&result, &packet) {
                turn.packets.push(ToServer::Failed {
                    task: *task,
                    error: error.to_string(),
                });
            }
            turn.absorb(result);
        }
        for callback in callbacks {
            turn.absorb(plugin.callback(&callback));
        }
        let now = self.started.map(|at| at.elapsed()).unwrap_or_default();
        turn.absorb(plugin.frame(now, keys));
        turn
    }

    /// The session ended: every resource's functions go with the runtime's states.
    pub fn close(&mut self) {
        self.plugin = None;
        self.refused = None;
        self.started = None;
    }
}

// The runtime is kept for the whole game and used by whichever of the game's threads ticks:
// it must be able to move between them.
const _: () = {
    const fn sendable<T: Send>() {}
    sendable::<Functions>();
};
