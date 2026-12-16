// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
#[derive(Debug)] pub enum VoiceError { Authentication, Position } // B-h §3.1 VoiceError
pub mod packet { pub struct Packet; /* B-h §3.3 Packet */ pub struct Received; /* B-h §3.3 Received */ }
pub mod client { // B-h stub
    use crate::{VoiceError, packet::{Packet, Received}}; // B-h stub
    pub struct Client<S> { pub player: u64, _stream: S } // B-h §3.2 Client
    impl<S: std::io::Read + std::io::Write> Client<S> { // B-h stub
        pub fn attach_over(_stream: S, _version: &str) -> Result<Self, VoiceError> { todo!("B-h §3.2 attach_over") }
        pub fn exchange(&mut self, _packet: Option<&Packet>) -> Result<Vec<Received>, VoiceError> { todo!("B-h §3.2 exchange") }
    } // B-h stub
} // B-h stub
