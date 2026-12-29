// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a native's name alone decides, worked out at its first call and kept: scripts call natives
//! many times a frame, and the lists of names are long.

use std::hash::Hasher;
use std::sync::OnceLock;

use super::effects::Effects;
use super::limits::Limit;

/// Kept with a native, and no part of what it is: two natives are the same whatever is known yet.
#[derive(Debug, Default)]
pub(crate) struct Known {
    pub(super) effects: OnceLock<Effects>,
    pub(super) limits: OnceLock<Vec<&'static Limit>>,
}

/// A copy may get another name, so it finds out for itself.
impl Clone for Known {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for Known {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Known {}

/// A native's id as its own hash in a map: it is a 64-bit hash already, from our own table.
#[derive(Clone, Copy, Default)]
pub(super) struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write_u64(&mut self, id: u64) {
        self.0 = id;
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = self.0.rotate_left(u8::BITS) ^ u64::from(*byte);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{all_limits, table};

    #[test]
    fn what_is_kept_is_what_the_lists_say() {
        for native in table().all() {
            let listed = || all_limits().filter(|limit| limit.native == native.name);
            assert!(native.limits().eq(listed()), "{}", native.name);
            assert!(native.limits().eq(listed()), "{} again", native.name);
            assert_eq!(native.effects(), native.effects_by_name());
            assert_eq!(table().by_hash(native.hash), Some(native));
        }
        assert!(all_limits().count() > 0);
    }

    #[test]
    fn what_is_known_yet_does_not_make_two_natives_differ() {
        let native = table().find("SET_ENTITY_HEADING").unwrap();
        let fresh = native.clone();
        let _ = (native.effects(), native.limits().count());
        assert_eq!(*native, fresh);
    }
}
