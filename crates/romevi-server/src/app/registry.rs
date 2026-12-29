// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every module's settings, each module's list named once. The console puts them in the one
//! table with the commands (`console::REGISTRY`), which the reader of server.toml is given.
use crate::config::Setting;

/// The settings of the server: the world's, the syncs' pace, voice's, connecting players', reach's,
/// the limit per address, the shared addresses, the threads', the console's from elsewhere (RCON),
/// the owner's relays', streamed assets', resources' files, database and recordings, the backups,
/// the license key, the anti-cheat, updates and the log's level.
pub(crate) const SETTINGS: &[&[Setting]] = &[
    &crate::world::SETTINGS,
    crate::world::pace::SETTINGS,
    crate::net::voice::SETTINGS,
    crate::identity::arrivals::SETTINGS,
    crate::net::reach::SETTINGS,
    crate::net::server_list::SETTINGS,
    crate::net::address_limit::SETTINGS,
    crate::net::shared_addresses::SETTINGS,
    crate::app::occlusion::SETTINGS,
    crate::app::threads::SETTINGS,
    crate::app::operators::SETTINGS,
    crate::net::owner_relay::SETTINGS,
    crate::resources::assets::SETTINGS,
    crate::store::files::SETTINGS,
    crate::store::database::SETTINGS,
    crate::store::backups::SETTINGS,
    crate::resources::recordings::SETTINGS,
    crate::portal::lease::SETTINGS,
    crate::guard::settings::SETTINGS,
    crate::update::SETTINGS,
    crate::panel::SETTINGS,
    crate::config::registry::SETTINGS,
];
