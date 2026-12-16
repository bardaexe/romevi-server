// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

#[derive(Clone)] pub struct Key { _b_c: () } // B-c §5.2 Key
impl Key { // B-c stub
    pub fn issue(&self, profile: u64, expires: u64) -> String { todo!("B-c §5.3 issue") }
    pub fn check(&self, ticket: &str, now: u64) -> Result<u64, TicketError> { todo!("B-c §5.4 check") }
} // B-c stub
#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum TicketError { Malformed, Forged, Expired } // B-c §5.5 TicketError
