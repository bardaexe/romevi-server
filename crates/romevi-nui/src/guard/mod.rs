// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The connection guard: the servers' pages' host connects only to addresses on the internet. The
//! player's own overlay, the same program ([`crate::social`]), does without it: its one page is ROME
//! VI's own and lists its one site itself.
//!
//! What a page may load is decided by name before the request is made ([`crate::web`]), but a
//! name says nothing of where it leads: a site's name can answer with an address on this PC or
//! the player's home network, and answer again differently a second later. So the program checks
//! the address every socket is actually connected or sent to, at that moment, and refuses
//! every address [`public`] does not call public. It holds on Windows, beside the page program's
//! AppContainer, and under Wine and Proton, where there is no container.
//!
//! How: the program redirects its own imports of Winsock's connecting and sending functions
//! (those of the program and of the libraries in its folder, never a system library) to
//! functions of the guard ([`start`], [`refresh`]), which ask [`policy`] and either go on to the
//! real function or fail with "permission denied", which a page sees as a network error. While
//! no page of a running resource lists a site the player allowed, the policy is [`Policy::Nothing`]: the
//! program connects nowhere at all.
//!
//! If the guard cannot be put in place (its self-test at the start fails), it is not [`live`]
//! and the host lets no page reach any site: it fails closed.
use std::{
    net::IpAddr,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

mod destination;
#[cfg(windows)]
mod hooks;
#[cfg(windows)]
mod imports;
mod public;

pub use destination::destination;
pub use public::public;

/// Where the program may connect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Policy {
    /// Nowhere: no page lists an allowed site.
    Nothing,
    /// Addresses on the internet only ([`public`]).
    Public,
}

/// The policy now, as a [`Policy`]'s number. [`Policy::Nothing`] at the start.
static POLICY: AtomicU8 = AtomicU8::new(Policy::Nothing as u8);
/// How many connections and sends the guard refused, since the start.
static REFUSED: AtomicU64 = AtomicU64::new(0);
/// Whether the guard is in the path (its self-test passed).
static LIVE: AtomicBool = AtomicBool::new(false);
/// What the log has been told.
static NOTICE: Mutex<Notice> = Mutex::new(Notice::new());

/// The address the self-test connects to: this PC, the discard port. Always refused.
const SELF_TEST: (IpAddr, u16) = (IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), SELF_TEST_PORT);
/// The discard service's port (RFC 863): nothing should answer it, and nothing is sent.
const SELF_TEST_PORT: u16 = 9;
/// The least time between two notes of refused connections.
pub const NOTE_EVERY: Duration = Duration::from_secs(60);

/// Whether `policy` lets the program connect to `address`.
pub fn decide(policy: Policy, address: IpAddr) -> bool {
    match policy {
        Policy::Nothing => false,
        Policy::Public => public(address),
    }
}

pub fn set_policy(policy: Policy) {
    POLICY.store(policy as u8, Ordering::Release);
}

pub fn policy() -> Policy {
    if POLICY.load(Ordering::Acquire) == Policy::Public as u8 {
        Policy::Public
    } else {
        Policy::Nothing
    }
}

/// Whether the policy now lets a socket go to the `sockaddr` in `bytes`. No address: no.
pub fn allows(bytes: &[u8]) -> bool {
    destination(bytes).is_some_and(|to| decide(policy(), to.ip()))
}

/// How many connections and sends the guard refused since the start.
pub fn refused() -> u64 {
    REFUSED.load(Ordering::Relaxed)
}

#[cfg(windows)]
fn count_refusal() {
    REFUSED.fetch_add(1, Ordering::Relaxed);
}

/// Whether the guard is in the path: until it is, no page may reach a site.
pub fn live() -> bool {
    LIVE.load(Ordering::Acquire)
}

/// Whether a library at `path` (lower case) comes from the program's folder `folder` (lower
/// case, without its last separator) or one below it.
pub fn in_folder(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with(['\\', '/']))
}

/// Put the guard in place and test it: the first thing the program does, before any thread.
/// Whether it is live.
pub fn start() -> bool {
    #[cfg(windows)]
    {
        let redirected = imports::install();
        let before = refused();
        let _ = std::net::TcpStream::connect(SELF_TEST);
        let after = refused();
        // The self-test's own refusal is not one to tell of (one thread: nothing else counts).
        REFUSED.store(before, Ordering::Relaxed);
        let passed = redirected > 0 && after > before;
        LIVE.store(passed, Ordering::Release);
        passed
    }
    #[cfg(not(windows))]
    {
        let _ = SELF_TEST;
        false
    }
}

/// Redirect the imports of libraries loaded since the last time (GStreamer loads its plugins
/// late). Cheap when nothing was loaded.
pub fn refresh() {
    #[cfg(windows)]
    imports::refresh();
}

/// What to write in the log at `now`, if anything: that the guard could not start (once), and
/// how many connections it refused since the last note (at most every [`NOTE_EVERY`]).
pub fn notes(now: Instant) -> Vec<String> {
    let mut notice = NOTICE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    notice.due(now, live(), refused())
}

/// What the log was told, and when.
#[derive(Debug, Default)]
pub struct Notice {
    /// The guard's start was told of.
    started: bool,
    /// The refusals told of so far.
    told: u64,
    /// When the last refusals were told of.
    last: Option<Instant>,
}

impl Notice {
    pub const fn new() -> Self {
        Self {
            started: false,
            told: 0,
            last: None,
        }
    }

    /// The notes due at `now`, with the guard `live` and `refused` refusals in all.
    pub fn due(&mut self, now: Instant, live: bool, refused: u64) -> Vec<String> {
        let mut notes = Vec::new();
        if !self.started {
            self.started = true;
            if !live {
                notes.push(
                    "pages cannot reach the web: the connection guard could not start".to_owned(),
                );
            }
        }
        let rested = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= NOTE_EVERY);
        if refused > self.told && rested {
            notes.push(format!(
                "a page's site led to an address on this PC or its network ({} connections \
                 refused)",
                refused - self.told
            ));
            self.told = refused;
            self.last = Some(now);
        }
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_refuses_everything_and_public_only_the_internet() {
        let internet: IpAddr = "8.8.8.8".parse().unwrap();
        let home: IpAddr = "192.168.1.1".parse().unwrap();
        assert!(!decide(Policy::Nothing, internet));
        assert!(!decide(Policy::Nothing, home));
        assert!(!decide(Policy::Public, home));
        assert!(decide(Policy::Public, internet));
    }

    #[test]
    fn a_library_of_the_programs_folder_is_its_own() {
        let folder = r"c:\games\romevi\nui";
        assert!(in_folder(r"c:\games\romevi\nui\romevi-nui.exe", folder));
        assert!(in_folder(
            r"c:\games\romevi\nui\plugins\gstsoup.dll",
            folder
        ));
        assert!(!in_folder(r"c:\games\romevi\nuiother\x.dll", folder));
        assert!(!in_folder(r"c:\windows\system32\ws2_32.dll", folder));
        assert!(!in_folder(folder, folder));
    }

    #[test]
    fn a_guard_that_did_not_start_is_told_once() {
        let mut notice = Notice::new();
        let now = Instant::now();
        assert_eq!(notice.due(now, false, 0).len(), 1);
        assert!(notice.due(now, false, 0).is_empty());
        let mut notice = Notice::new();
        assert!(notice.due(now, true, 0).is_empty());
    }

    #[test]
    fn refusals_are_told_at_most_once_a_minute() {
        let mut notice = Notice::new();
        let start = Instant::now();
        let first = notice.due(start, true, 3);
        assert_eq!(first.len(), 1);
        assert!(first[0].contains("(3 connections refused)"));
        assert!(notice.due(start + NOTE_EVERY / 2, true, 5).is_empty());
        let later = notice.due(start + NOTE_EVERY, true, 5);
        assert!(later[0].contains("(2 connections refused)"));
        assert!(notice.due(start + NOTE_EVERY * 3, true, 5).is_empty());
    }
}
