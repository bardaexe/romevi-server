// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::Store; // B-c stub
#[derive(Clone, Debug, PartialEq, Eq)] pub(crate) struct Reason { _b_c: String } // B-c §2.2 Reason
impl Reason { pub(crate) fn parse(text: &str) -> Option<Self> { todo!("B-c §2.3 Reason::parse") } }
impl Store { pub(crate) fn is_banned(&self, account: u64) -> anyhow::Result<bool> { todo!("B-c §2.6 is_banned") } }
