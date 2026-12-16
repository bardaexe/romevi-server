// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player's game asks of the server's resources on the control stream: which run
//! (`RESOURCES`) and the framework's own events (`EVENT`).

use super::Connection;
use romevi_session::Error;
use romevi_session::resource::{Event, ResourceInfo, running};

impl Connection {
    /// The resources running on the server, each with the version of its page.
    pub fn resources(&mut self) -> Result<Vec<ResourceInfo>, Error> {
        self.wire.write("RESOURCES")?;
        running(&self.wire.read()?)
    }

    /// Send the server one of the framework's events and wait until it is taken (`OK`) or
    /// refused (`ERROR rate`, `ERROR resource`, ...). Which events a server takes is its rule.
    pub fn send_event(&mut self, event: &Event) -> Result<(), Error> {
        let request = event.request()?;
        self.wire.write(&request)?;
        self.acknowledged()
    }
}
