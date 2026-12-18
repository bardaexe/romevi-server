// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every module's settings, each module's list named once. The console puts them in the one
//! table with the commands (`console::REGISTRY`), which the reader of server.cfg is given.
use crate::config::Setting;

/// The settings of the server: the world's, voice's, reach's, streamed assets', the license key,
/// updates, the built-in resources' and the log's level.
pub(crate) const SETTINGS: &[&[Setting]] = &[
    &crate::world::SETTINGS,
    crate::net::voice::SETTINGS,
    crate::net::reach::SETTINGS,
    crate::resources::assets::SETTINGS,
    crate::portal::lease::SETTINGS,
    crate::update::SETTINGS,
    crate::resources::builtin::SETTINGS,
    crate::config::registry::SETTINGS,
];
