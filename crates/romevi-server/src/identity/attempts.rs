// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The limit on wrong passwords: counted for the address they come from and, in the game, for the
//! player too. Nobody else is locked out by somebody's guessing, the owner least of all.
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv6Addr},
    time::{Duration, Instant},
};

/// How many wrong ones there may be within [`WITHIN`].
pub(crate) const MOST_WRONG: u32 = 5;
/// The time they are counted over.
pub(crate) const WITHIN: Duration = Duration::from_secs(10 * 60);
/// How long nothing is taken after that.
pub(crate) const LOCKED_FOR: Duration = Duration::from_secs(15 * 60);
/// The most sources remembered.
const MOST_SOURCES: usize = 4096;
/// The bits of an IPv6 address that name its network: a subscriber has at least a /64.
const IPV6_NETWORK_BITS: u32 = 64;

/// Whom a wrong password counts against.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    Address(IpAddr),
    Player(String),
}

impl Source {
    /// The address `ip`, an IPv6 one as its network.
    pub(crate) fn address(ip: IpAddr) -> Self {
        Self::Address(match ip.to_canonical() {
            IpAddr::V6(v6) => {
                let network = u128::MAX << (u128::BITS - IPV6_NETWORK_BITS);
                Ipv6Addr::from(u128::from(v6) & network).into()
            }
            v4 => v4,
        })
    }
}

/// What a password given came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Right,
    /// Wrong; this many more may be.
    Wrong(u32),
    /// Not even looked at, or the last wrong one there may be: for this long.
    Locked(Duration),
}

/// The wrong ones of one source.
#[derive(Clone, Copy, Debug)]
struct Count {
    wrong: u32,
    /// When the first of them was.
    since: Instant,
    locked: Option<Instant>,
}

impl Count {
    fn over(&self, now: Instant) -> bool {
        match self.locked {
            Some(until) => now >= until,
            None => now.saturating_duration_since(self.since) >= WITHIN,
        }
    }
}

/// The wrong passwords of late.
#[derive(Debug, Default)]
pub(crate) struct Attempts(HashMap<Source, Count>);

impl Attempts {
    /// How long none of `sources` is taken from at `now`, if one is locked.
    pub(crate) fn locked(&self, sources: &[Source], now: Instant) -> Option<Duration> {
        let locks = sources
            .iter()
            .filter_map(|source| self.0.get(source)?.locked);
        locks
            .filter(|until| *until > now)
            .max()
            .map(|until| until.saturating_duration_since(now))
    }

    /// Looks whether what `sources` gave is `right`, unless one of them is locked, and counts it
    /// against each when it is not.
    pub(crate) fn judge(
        &mut self,
        sources: &[Source],
        now: Instant,
        right: impl FnOnce() -> bool,
    ) -> Verdict {
        if let Some(left) = self.locked(sources, now) {
            return Verdict::Locked(left);
        }
        if right() {
            for source in sources {
                self.0.remove(source);
            }
            return Verdict::Right;
        }
        let wrong = sources
            .iter()
            .map(|source| self.count(source.clone(), now))
            .max()
            .unwrap_or(MOST_WRONG);
        match MOST_WRONG.saturating_sub(wrong) {
            0 => Verdict::Locked(LOCKED_FOR),
            left => Verdict::Wrong(left),
        }
    }

    /// One more wrong one of `source`'s: how many there are.
    fn count(&mut self, source: Source, now: Instant) -> u32 {
        self.make_room(&source, now);
        let count = self.0.entry(source).or_insert(Count {
            wrong: 0,
            since: now,
            locked: None,
        });
        if count.over(now) {
            *count = Count {
                wrong: 0,
                since: now,
                locked: None,
            };
        }
        count.wrong += 1;
        if count.wrong >= MOST_WRONG {
            count.locked = Some(now + LOCKED_FOR);
        }
        count.wrong
    }

    /// Room for `source`: what is over goes first, then the oldest, one that is locked last.
    fn make_room(&mut self, source: &Source, now: Instant) {
        if self.0.len() < MOST_SOURCES || self.0.contains_key(source) {
            return;
        }
        self.0.retain(|_, count| !count.over(now));
        if self.0.len() < MOST_SOURCES {
            return;
        }
        let oldest = self
            .0
            .iter()
            .min_by_key(|(_, count)| (count.locked.is_some(), count.since))
            .map(|(source, _)| source.clone());
        if let Some(oldest) = oldest {
            self.0.remove(&oldest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(address: &str) -> Source {
        Source::address(address.parse().unwrap())
    }

    #[test]
    fn guessing_locks_its_own_address_and_nobody_else() {
        let (mut attempts, start) = (Attempts::default(), Instant::now());
        let guesser = [from("203.0.113.7")];
        for left in (1..MOST_WRONG).rev() {
            let verdict = attempts.judge(&guesser, start, || false);
            assert_eq!(verdict, Verdict::Wrong(left));
        }
        let last = attempts.judge(&guesser, start, || false);
        assert_eq!(last, Verdict::Locked(LOCKED_FOR));
        // Locked: the right one is not even looked at.
        let later = start + Duration::from_secs(60);
        let looked = attempts.judge(&guesser, later, || unreachable!("not looked at"));
        assert_eq!(
            looked,
            Verdict::Locked(LOCKED_FOR - Duration::from_secs(60))
        );
        let owner = [from("127.0.0.1")];
        assert_eq!(attempts.judge(&owner, later, || true), Verdict::Right);
        // Afterwards the count begins again.
        let after = start + LOCKED_FOR;
        let again = attempts.judge(&guesser, after, || false);
        assert_eq!(again, Verdict::Wrong(MOST_WRONG - 1));
    }

    #[test]
    fn a_player_who_changes_address_is_counted_on() {
        let (mut attempts, now) = (Attempts::default(), Instant::now());
        let player = Source::Player("account:7".into());
        for host in 1..MOST_WRONG {
            let sources = [from(&format!("203.0.113.{host}")), player.clone()];
            let left = MOST_WRONG - host;
            assert_eq!(
                attempts.judge(&sources, now, || false),
                Verdict::Wrong(left)
            );
        }
        let sources = [from("203.0.113.200"), player];
        let verdict = attempts.judge(&sources, now, || false);
        assert_eq!(verdict, Verdict::Locked(LOCKED_FOR));
        // The address they came from last may still try for somebody else.
        assert_eq!(attempts.locked(&[from("203.0.113.200")], now), None);
    }

    #[test]
    fn an_ipv6_network_is_one_address() {
        assert_eq!(from("2001:db8:1:2::1"), from("2001:db8:1:2:ffff::9"));
        assert_ne!(from("2001:db8:1:2::1"), from("2001:db8:1:3::1"));
        assert_eq!(from("::ffff:203.0.113.7"), from("203.0.113.7"));
    }

    #[test]
    fn a_right_one_and_time_forget_the_wrong_ones() {
        let (mut attempts, start) = (Attempts::default(), Instant::now());
        let source = [from("203.0.113.7")];
        attempts.judge(&source, start, || false);
        assert_eq!(attempts.judge(&source, start, || true), Verdict::Right);
        let fresh = Verdict::Wrong(MOST_WRONG - 1);
        assert_eq!(attempts.judge(&source, start, || false), fresh);
        assert_eq!(attempts.judge(&source, start + WITHIN, || false), fresh);
    }

    #[test]
    fn many_addresses_do_not_grow_the_memory_or_free_who_is_locked() {
        let (mut attempts, now) = (Attempts::default(), Instant::now());
        let locked = [from("203.0.113.7")];
        for _ in 0..MOST_WRONG {
            attempts.judge(&locked, now, || false);
        }
        for number in 0..(MOST_SOURCES as u32 + 10) {
            let address = IpAddr::from((0x0a00_0000 + number).to_be_bytes());
            attempts.judge(&[Source::address(address)], now, || false);
        }
        assert_eq!(attempts.0.len(), MOST_SOURCES);
        assert!(attempts.locked(&locked, now).is_some());
    }
}
