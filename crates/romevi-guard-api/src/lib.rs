// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! The interface between ROME VI's public programs and its anti-cheat, which is a separate
//! program with its own license and is not in this repository. This crate is all the two share:
//!
//! - [`observation`]: what a server tells the anti-cheat library happened, and [`facts`]: what
//!   such a record holds.
//! - [`reply`]: what comes back, a [`signal`] about a player above all.
//! - [`host`]: the messages between a server and the process that runs the library for it.
//! - [`pipe`]: the messages between the game and the anti-cheat program on a player's PC.
//! - [`topic`]: the questions a game knows on it.
//! - [`library`]: the C functions a server calls the library through, and their safe wrapper.
//! - [`stub`]: the library's place when there is none: it takes everything and says nothing.
//!
//! Everything here builds and works without the anti-cheat. Codes, topics and the words between
//! the two sides of the anti-cheat are numbers and bytes this crate gives no meaning to. Each side names its [`INTERFACE_VERSION`]
//! first, and two that differ do not talk: the public program then runs as without an anti-cheat.
//!
//! Records are little-endian, start with their schema's number, and are read whole or refused:
//! nothing here allocates more than the bytes it was given.

mod codec;
pub mod facts;
pub mod host;
pub mod library;
pub mod observation;
pub mod pipe;
pub mod reply;
pub mod signal;
pub mod stub;
pub mod topic;

pub use codec::Malformed;
pub use facts::Fact;
pub use library::{Library, StartError};
pub use observation::Observation;
pub use reply::Reply;
pub use signal::Signal;

/// The version of everything in this crate. A change either side cannot read raises it.
pub const INTERFACE_VERSION: u32 = 2;

/// The longest record or message, encoded, in bytes: a buffer of this size always suffices.
pub const RECORD_MAX: usize = 64 * 1024;
