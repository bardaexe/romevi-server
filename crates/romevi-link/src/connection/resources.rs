// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player's game asks of the server's resources on the control stream: which run
//! (`RESOURCES`), a page at a time.

use super::Connection;
use romevi_session::Error;
use romevi_session::resource::{GATHER_TRIES, Gathered, Gathering, ResourceInfo, request, running};

impl Connection {
    /// The resources running on the server, each with the version of its page, read page by
    /// page. A list that keeps changing while it is read is refused (`Error::Resource`) after
    /// [`GATHER_TRIES`] readings; the next look reads it again.
    pub fn resources(&mut self) -> Result<Vec<ResourceInfo>, Error> {
        let mut gathered = Gathered::default();
        let mut tries = 0;
        loop {
            let answer = self.control.ask(&request(gathered.next()))?;
            match gathered.take(running(&answer)?)? {
                Gathering::More => {}
                Gathering::Done(resources) => return Ok(resources),
                Gathering::Changed => {
                    tries += 1;
                    if tries >= GATHER_TRIES {
                        return Err(Error::Resource);
                    }
                }
            }
        }
    }
}
