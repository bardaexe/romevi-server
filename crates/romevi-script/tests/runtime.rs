// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_script::{Outbound, Runtime, manifest::Manifest};
use romevi_session::resource::{self, cache::CachedResource};
use std::collections::BTreeMap;
fn bundle(name: &str, script: &str) -> CachedResource { todo!("B-g §10.1 bundle") }


/// A resource is standard Lua 5.4: other dialects' additions are syntax errors.
#[test]
fn a_resource_is_standard_lua() {
    let plain = bundle("plain", "local a = 1 a += 1");
    assert!(Runtime::new().start(&plain).is_err());
}
