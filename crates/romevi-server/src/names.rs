// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

pub const MAX_LEN: usize = 20; // B-c §3.1 MAX_LEN
#[derive(Clone, Debug)] pub struct Rules { _b_c: () } // B-c §3.4 Rules
impl Default for Rules { fn default() -> Self { todo!("B-c §3.4 Rules::default") } }
impl Rules { pub fn with_words(self, text: &str) -> Self { todo!("B-c §3.5 with_words") } }
