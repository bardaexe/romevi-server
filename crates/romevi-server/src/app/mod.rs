// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The composition root: the server, what every thread shares and the lobby; the hub's calls of
//! the world's rules (given the time and the owner's settings) and the I/O they need.
mod ammo;
pub(crate) mod arrivals;
pub(crate) mod backups;
mod body_poses;
mod buckets;
mod budgets;
pub(crate) mod catalog;
pub(crate) mod comings;
mod database;
mod dispatch;
mod entities;
pub(crate) mod events;
mod fires;
pub(crate) mod guard;
pub(crate) mod hub;
pub(crate) mod lobby;
pub(crate) mod looks;
mod models;
pub(crate) mod moderation;
pub(crate) mod mods;
pub(crate) mod money;
pub(crate) mod occlusion;
pub(crate) mod operators;
pub(crate) mod owner_relay;
pub(crate) mod panel;
pub(crate) mod personal_vehicles;
mod players;
mod portal;
pub(crate) mod profiling;
mod questions;
pub(crate) mod reach;
mod registry;
pub(crate) mod restart;
mod scope;
pub(crate) mod server;
mod server_list;
mod settings;
mod sight;
mod sync;
pub(crate) mod systems;
pub(crate) mod threads;
mod turnstile;
mod update;

#[cfg(test)]
mod tests;
pub(crate) use crate::world::roster::Requester;
pub(crate) use hub::Hub;
pub(crate) use lobby::{Lobby, Seat, SeatLink};
pub(crate) use registry::SETTINGS;
pub(crate) use sync::{Answered, Arrival, Outcome, Waiting, clock_since};
