// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Rule 4 of the reference (docs/design/SCRIPT-API.md, 8.5): the examples. Each example is a
//! server script, as the brief of section 10 says, and is checked here:
//!
//! - it is Pluto that compiles, in the default mode and in compatible mode, without a warning;
//! - every name it uses exists on the side where it is used: on the server, or inside an
//!   in-game function (`InGameFunction(function(...) ... end)`, where only the names of 5.2
//!   are), and every native is called by its name in its domain, with as many arguments as it
//!   has parameters (a `Vector3` may be three numbers);
//! - the brief's hard rules (10.1) that a machine can check: no `...` placeholder, no weapon,
//!   model, weather, key, animation or web address but those rule 5 allows (or the entry's own
//!   reference gives), no position farther than 30 m from the one it allows, 3 to 12 lines (16
//!   with an in-game function, as the brief's own model has 13), none of the deleted API's names,
//!   no other platform named;
//! - it sits in its entry's examples file: beside the `*.api.toml` that describes the entry, or
//!   for a native in the file of its domain;
//! - it starts as a resource of its own in the server's resource host, its manifest
//!   `scripts = ["server.lua"]`, runs its first tick and stops, without an error;
//! - with [`COVERAGE`] on, every class, function, method and hook has an example, and no native's
//!   example is still `todo`.

mod brief;
mod check;
mod lex;
mod load;
mod natives;
mod report;
mod run;
#[cfg(test)]
mod tests;

use brief::*;
use check::*;
use lex::*;
pub use load::*;
pub use report::*;
pub use run::*;
