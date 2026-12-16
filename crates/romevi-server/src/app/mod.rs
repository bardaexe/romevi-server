// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The composition root: the server, what every thread shares and the lobby. `ops` holds the
//! hub's operations that become the world's rules later.
pub(crate) mod catalog;
mod dispatch;
mod entities;
pub(crate) mod hub;
pub(crate) mod lobby;
pub(crate) mod ops;
mod questions;
pub(crate) mod server;
mod sync;
pub(crate) use crate::world::roster::Requester;
pub(crate) use hub::Hub;
pub(crate) use lobby::{Lobby, Seat, SeatLink};
