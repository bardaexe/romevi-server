// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's files as the server holds them, and the hash that names their version.
use super::*;
use std::collections::BTreeMap;

pub struct CachedResource {
    pub info: ResourceInfo,
    pub files: BTreeMap<String, Vec<u8>>,
}

pub fn version_hash(files: &BTreeMap<String, Vec<u8>>) -> String {
    let mut body = String::new();
    for (path, bytes) in files {
        body.push_str(&format!("{path}:{}:{}\n", bytes.len(), hash(bytes)));
    }
    hash(body.as_bytes())
}
