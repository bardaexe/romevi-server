// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player's game asks of the server's resources on the control stream: which run
//! (`RESOURCES`).

use super::Connection;
use romevi_session::Error;
use romevi_session::resource::{ResourceInfo, running};

impl Connection {
    /// The resources running on the server, each with the version of its page.
    pub fn resources(&mut self) -> Result<Vec<ResourceInfo>, Error> {
        self.wire.write("RESOURCES")?;
        running(&self.wire.read()?)
    }
}
