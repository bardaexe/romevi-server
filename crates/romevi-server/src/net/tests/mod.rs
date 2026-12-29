// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The connection tests: the lobby, end to end over QUIC, and the handlers over a byte stream.
//! Each file takes the names below with `use super::*`.
#![allow(unused_imports)]
use crate::{
    app::{Hub, Lobby, Requester, Seat, lobby::SeatLink, server::fresh_identity},
    identity::{auth, moderation, token::key_matches},
    net::{
        connection::{Link, MIN_REQUEST_GAP, word},
        control::Member,
    },
    store::accounts,
    world::roster::{GRACE, Handover},
    *,
};
use romevi_quic::{Close, Endpoint, Fingerprint, Identity};
use romevi_session::{
    Duplex, Error, FREE_ROAM, FREE_ROAM_WITHIN, MAX_PLAYERS, MODE, Motion, PLAYER_CEILING,
    PLAYER_ROLE, Player, PlayerId, VERSION, Wire, push, validate_key, validate_name,
};
use std::{
    collections::{BTreeMap, HashMap},
    io,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

mod capacity;
mod capture;
mod expiry;
mod goodbye;
mod listening;
mod lobby;
mod names;
mod quic;
mod shooting;
mod slow_disk;
mod slow_games;
mod speech;
mod stream;
mod vouch;
