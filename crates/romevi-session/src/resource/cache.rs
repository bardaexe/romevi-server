// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's files as the server holds them, and the hash that names their version.
use super::*; // B-a stub
use std::collections::BTreeMap;
pub struct CachedResource { pub info: ResourceInfo, pub files: BTreeMap<String, Vec<u8>>, } // B-a §5.1 CachedResource
pub fn version_hash(files: &BTreeMap<String, Vec<u8>>) -> String { let _ = files; todo!("B-a §5.2 version_hash") }
