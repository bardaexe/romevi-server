// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player's game asks of the server's resources on the control stream: which run
//! (`RESOURCES`) and the framework's own events (`EVENT`). Their pages' files come on the files
//! stream ([`crate::files`]).
use super::*; // B-a stub
use crate::Connection; // B-a stub
impl Connection { // B-a stub
    pub fn resources(&mut self) -> Result<Vec<ResourceInfo>, Error> { todo!("B-a §4.2 resources") }
    pub fn send_event(&mut self, event: &Event) -> Result<(), Error> { let _ = event; todo!("B-a §4.3 send_event") }
} // B-a stub
