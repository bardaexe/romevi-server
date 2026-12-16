// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The license lease: the key that lets one server run at a time.
use crate::config::{Setting, Takes, Value, When};

/// The license key's setting: the portal's key for this server, read from server.cfg at start
/// and kept by the reader (never logged).
pub(crate) const SETTINGS: &[Setting] = &[Setting {
    name: "license_key",
    takes: Takes::Text,
    default: Value::Unset,
    owner: module_path!(),
    when: When::Start,
    variable: false,
}];
