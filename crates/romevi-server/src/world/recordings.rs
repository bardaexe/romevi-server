// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The rules of resources' recordings of players, plain: what the owner allows, and whether a
//! recording may start or a part be kept. The sizes and counts are given; nothing here reads a
//! disk or a clock.

/// What the owner allows (`recordings_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    /// The bytes one resource keeps, every recording together; 0 turns recordings off.
    pub resource: u64,
    /// The bytes every resource keeps together.
    pub total: u64,
    /// The recordings under way on the whole server.
    pub at_once: usize,
}

/// What is under way and kept now, as a rule weighs it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Use {
    /// The bytes the resource keeps.
    pub resource: u64,
    /// The bytes every resource keeps.
    pub total: u64,
    /// The recordings under way on the server.
    pub under_way: usize,
    /// Whether this player is being recorded already in this kind.
    pub player_busy: bool,
}

/// Recordings are off on this server.
pub(crate) const OFF: &str = "recordings are off on this server (recordings_max_resource_mb 0)";
/// As many recordings as the owner allows are under way.
pub(crate) const BUSY: &str = "as many recordings as the server allows are under way";
/// The player is recorded in this kind already.
pub(crate) const PLAYER_BUSY: &str = "this player is being recorded already";
/// No room is left.
pub(crate) const FULL: &str = "the recordings' room on this server is full";

/// Whether a recording may start, given what is in use: why not, if not.
pub(crate) fn may_start(limits: &Limits, used: &Use) -> Result<(), &'static str> {
    if limits.resource == 0 {
        return Err(OFF);
    }
    if used.player_busy {
        return Err(PLAYER_BUSY);
    }
    if used.under_way >= limits.at_once {
        return Err(BUSY);
    }
    if used.resource >= limits.resource || used.total >= limits.total {
        return Err(FULL);
    }
    Ok(())
}

/// Whether a part of `bytes` may be kept: false when it would pass a limit (the recording ends,
/// `full`, and what was kept stays a valid file).
pub(crate) fn may_keep(limits: &Limits, used: &Use, bytes: u64) -> bool {
    used.resource.saturating_add(bytes) <= limits.resource
        && used.total.saturating_add(bytes) <= limits.total
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        resource: 100,
        total: 150,
        at_once: 2,
    };

    #[test]
    fn a_recording_starts_only_within_the_owners_limits() {
        assert_eq!(may_start(&LIMITS, &Use::default()), Ok(()));
        let off = Limits {
            resource: 0,
            ..LIMITS
        };
        assert_eq!(may_start(&off, &Use::default()), Err(OFF));
        let busy = Use {
            under_way: 2,
            ..Use::default()
        };
        assert_eq!(may_start(&LIMITS, &busy), Err(BUSY));
        let player = Use {
            player_busy: true,
            ..Use::default()
        };
        assert_eq!(may_start(&LIMITS, &player), Err(PLAYER_BUSY));
        let full = Use {
            resource: 100,
            ..Use::default()
        };
        assert_eq!(may_start(&LIMITS, &full), Err(FULL));
        let everyone = Use {
            total: 150,
            ..Use::default()
        };
        assert_eq!(may_start(&LIMITS, &everyone), Err(FULL));
    }

    #[test]
    fn a_part_is_kept_only_while_it_fits() {
        let used = Use {
            resource: 90,
            total: 90,
            ..Use::default()
        };
        assert!(may_keep(&LIMITS, &used, 10));
        assert!(!may_keep(&LIMITS, &used, 11), "the resource's room");
        let others = Use {
            resource: 10,
            total: 145,
            ..Use::default()
        };
        assert!(!may_keep(&LIMITS, &others, 10), "everyone's room");
    }
}
