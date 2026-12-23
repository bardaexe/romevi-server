// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The command line a host is started with.

use std::collections::BTreeMap;

/// The handles and the size every host is given.
pub(super) struct Arguments {
    pub(super) input: usize,
    pub(super) output: usize,
    pub(super) frame: usize,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// The command line's names and values.
pub(super) fn values(mut args: impl Iterator<Item = String>) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    while let (Some(name), Some(value)) = (args.next(), args.next()) {
        values.insert(name, value);
    }
    values
}

pub(super) fn number(values: &BTreeMap<String, String>, name: &str) -> Option<usize> {
    values.get(name)?.parse().ok()
}

pub(super) fn arguments(values: &BTreeMap<String, String>) -> Option<Arguments> {
    let number = |name: &str| number(values, name);
    Some(Arguments {
        input: number("--control-in")?,
        output: number("--control-out")?,
        frame: number("--frame")?,
        width: u32::try_from(number("--width")?).ok()?,
        height: u32::try_from(number("--height")?).ok()?,
    })
}
