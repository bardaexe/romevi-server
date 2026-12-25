// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's consent to a server's captures (screenshots, and later recordings), and the
//! sign that shows them: [`consent`] the plain state, [`prompt`] the framework's own prompt and
//! the launcher's answers, [`sign`] what is drawn over the game while a capture is taken.

pub(crate) mod consent;
pub(crate) mod prompt;
pub(crate) mod sign;

pub(crate) use prompt::{allows, clear, decided, holds, server_name, start, take_callback, want};
