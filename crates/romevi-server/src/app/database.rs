// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources' database and the backups, given to the server before its resources start.

use crate::app::{Hub, server::Server};
use crate::store::{
    backups::Places,
    database::{Database, Kind, Options},
};
use std::{path::PathBuf, sync::Arc};

impl Server {
    /// Opens the database of the resources' tables and waits until it answers; an error when it
    /// does not, or when the settings are wrong. Before the resources.
    pub fn set_database(&self, options: Options) -> anyhow::Result<()> {
        let database = Database::new(options)?;
        database.ready()?;
        if database.kind() != Kind::Sqlite {
            let place = database.options().place();
            info!("server", "the resources' tables are in {place}");
        }
        if self.shared.data.database.set(database).is_err() {
            anyhow::bail!("the resources' database is already configured");
        }
        Ok(())
    }

    /// Keeps backups in `folder` of the files at `places` and the tables `database` describes,
    /// by the clock and on demand.
    pub fn set_backups(
        &self,
        folder: PathBuf,
        places: Places,
        database: Options,
    ) -> anyhow::Result<()> {
        self.shared.open_backups(folder, places, database)
    }
}

impl Hub {
    /// The resources' database, once the server opened it.
    pub(crate) fn database(&self) -> Option<&Arc<Database>> {
        self.data.database.get()
    }
}
