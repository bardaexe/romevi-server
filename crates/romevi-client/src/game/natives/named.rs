// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The natives the framework names in its own code, each found in the table once.
//!
//! A search by name ([`romevi_natives::Table::find`]) builds the name again in another spelling
//! and hashes it. The framework's own calls name their native with [`native!`] instead: the
//! call site keeps a [`NamedNative`] in a `static` of its own, which finds the native on its
//! first call and keeps it. Names that come from scripts are still searched every time.

use std::sync::OnceLock;

use romevi_natives::Native;

/// A native named in the framework's own code, found in the table on first use and kept: what
/// [`native!`] makes for one call site.
pub(crate) struct NamedNative {
    name: &'static str,
    found: OnceLock<Option<&'static Native>>,
}

impl NamedNative {
    pub(crate) const fn new(name: &'static str) -> Self {
        Self {
            name,
            found: OnceLock::new(),
        }
    }

    /// The name as the call site writes it.
    pub(crate) fn name(&self) -> &'static str {
        self.name
    }

    /// The native, found once; none when this game build has no such native. In debug builds
    /// every use checks that it is still the one a search by name gives.
    pub(crate) fn native(&self) -> Option<&'static Native> {
        let found = *self
            .found
            .get_or_init(|| romevi_natives::table().find(self.name));
        debug_assert!(
            same(found, romevi_natives::table().find(self.name)),
            "{} was found once as another native than a search gives now",
            self.name
        );
        found
    }
}

/// Whether two answers of the table are the same native (the same entry, not an equal one).
pub(crate) fn same(a: Option<&Native>, b: Option<&Native>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => std::ptr::eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// How a call names its native: a [`NamedNative`] from [`native!`], found once, or a plain
/// name, searched on every call (what the ported game UI and key prompts write).
pub(crate) trait NativeName: Copy {
    /// The name as the call site writes it, for the log.
    fn name(self) -> &'static str;
    /// The native; none when this game build has no such native.
    fn native(self) -> Option<&'static Native>;
}

impl NativeName for &'static NamedNative {
    fn name(self) -> &'static str {
        NamedNative::name(self)
    }

    fn native(self) -> Option<&'static Native> {
        NamedNative::native(self)
    }
}

impl NativeName for &'static str {
    fn name(self) -> &'static str {
        self
    }

    fn native(self) -> Option<&'static Native> {
        romevi_natives::table().find(self)
    }
}

/// `native!("SET_ENTITY_HEALTH")`: the native of that name for this call site, found in the
/// table on its first call and kept in the site's own `static` (a `&'static NamedNative`). The
/// name is a string literal, or a `const` of `&str` beside the call.
macro_rules! native {
    ($name:expr) => {{
        static NATIVE: $crate::game::natives::NamedNative =
            $crate::game::natives::NamedNative::new($name);
        &NATIVE
    }};
}

pub(crate) use native;
