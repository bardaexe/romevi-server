// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The key prompts: the framework's copy of the title's icon movie, with a key cap for every
//! key, the PlayStation symbols and live icons, and what each prompt shows now (the player's
//! keys for the pad control it names, in the situation the player is in).
//!
//! Pure: no game, no window, no file but the one [`watch`] reads. The client crate hooks the
//! title and feeds this crate what it sees.
//!
//! Parts are ported from VODKA (by skuza, a fork of larp), GPL-3.0-or-later; each such file
//! says so at its top, and `crates/romevi-client/NOTICE.md` lists them.

pub mod bindings;
pub mod choose;
pub mod device;
pub mod formats;
pub mod icons;
pub mod labels;
pub mod live;
pub mod movie;
pub mod pad;
pub mod playstation;
pub mod rules;
pub mod watch;
