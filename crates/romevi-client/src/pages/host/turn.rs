// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A run's turns ([`Nui::run`]): one thing carried to the host, the host judged, and a host
//! without the network started again for the pages that need it.

use std::{
    io::Write,
    sync::mpsc,
    time::{Duration, Instant},
};

use romevi_nui::{
    ipc::{self, ToHost},
    launch,
};

use super::process::{Nui, Out};
use super::watchdog::{
    Arrivals, Ended, Failure, Health, Heard, QUIT, SLOW, SLOW_EVERY, judge, restart_for_network,
    seconds,
};

/// How long the outbox is waited on while pages for the network arrive.
pub(super) const WAIT_WHILE_ARRIVING: Duration = Duration::from_millis(50);
/// How long the outbox is waited on otherwise, between looks at the host.
pub(super) const WAIT_FOR_WORDS: Duration = Duration::from_millis(250);

/// What [`Nui::carry`] did.
pub(super) enum Carried {
    On,
    /// The host's pipe broke.
    Broken,
    Ended(Ended),
}

/// What came of a word written to the host.
fn carried(written: std::io::Result<()>) -> Carried {
    match written {
        Ok(()) => Carried::On,
        Err(_) => Carried::Broken,
    }
}

/// What a run watches from one turn to the next.
pub(super) struct Watch {
    /// Whether the host was started with the network.
    pub(super) network: bool,
    /// Pages that list sites, come while this host has no network.
    pub(super) arrivals: Arrivals,
    /// Whether its first turn was told.
    pub(super) told_up: bool,
    /// Since when its loop is slow (the longest it went without a turn meanwhile, and when
    /// that was last told).
    pub(super) slow: Option<(Duration, Instant)>,
}

impl Watch {
    /// The watch of a run started with the network or without, before its first turn.
    pub(super) fn new(network: bool) -> Self {
        Self {
            network,
            arrivals: Arrivals::default(),
            told_up: false,
            slow: None,
        }
    }

    /// The host judged by what it said (`now`): ended when it stopped, its first turn and a slow
    /// loop told.
    pub(super) fn judged(
        &mut self,
        host: &launch::Host,
        now: &Heard,
        started: Instant,
    ) -> Option<Ended> {
        match judge(now, started.elapsed()) {
            Health::Starting => {}
            Health::Stopped(reason) => {
                host.kill();
                return Some(Ended::Failed(Failure::Other(reason)));
            }
            Health::Running { age } => {
                if !self.told_up
                    && let Some(up) = now.up
                {
                    self.told_up = true;
                    tracing::info!(
                        "pages (NUI): the host is up: its main loop turned {} s after its start",
                        seconds(up)
                    );
                }
                if age > SLOW {
                    let longest = self.slow.map_or(age, |(longest, _)| longest.max(age));
                    let due = self
                        .slow
                        .is_none_or(|(_, told)| told.elapsed() >= SLOW_EVERY);
                    let told = if due {
                        tracing::warn!(
                            "pages (NUI): the host's main loop has not turned for {} s (step \
                             {}); it still speaks, so it waits for processor time or is stuck \
                             in that step",
                            seconds(age),
                            now.step()
                        );
                        Instant::now()
                    } else {
                        self.slow.map_or_else(Instant::now, |(_, told)| told)
                    };
                    self.slow = Some((longest, told));
                } else if let Some((longest, _)) = self.slow.take() {
                    tracing::info!(
                        "pages (NUI): the host's main loop turns again (it went up to {} s \
                         without a turn)",
                        seconds(longest)
                    );
                }
            }
        }
        None
    }
}

impl Nui {
    /// `resource`'s page as the host is told of it, and whether it lists sites; none when it was
    /// unloaded or is left out.
    fn told(&self, resource: &str) -> Option<(ToHost, bool)> {
        let page = self.pages.lock().ok().and_then(|pages| {
            let shown = pages.get(resource).filter(|shown| !shown.held)?;
            Some((shown.message(), !shown.sites().is_empty()))
        });
        page.or_else(|| self.builtin_shown(resource))
    }

    /// One thing for host `run` (or the outbox's silence): said to it, or what it means for it.
    pub(super) fn carry(
        &self,
        next: Result<Out, mpsc::RecvTimeoutError>,
        host: &launch::Host,
        output: &mut impl Write,
        watch: &mut Watch,
        run: u64,
    ) -> Carried {
        match next {
            Ok(Out::Say(message)) => {
                if ipc::write(output, &message).is_err() {
                    return Carried::Broken;
                }
            }
            Ok(Out::Page(resource)) => {
                match self.told(&resource) {
                    // It needs the network this host was started without: the next host
                    // shows it, started once the pages stop arriving.
                    Some((_, true)) if !watch.network => watch.arrivals.arrived(Instant::now()),
                    // Loaded anew, it is given again what it holds.
                    Some((message, _)) => {
                        let mut words = [Some(message), self.focus_again(&resource)]
                            .into_iter()
                            .flatten();
                        if words.any(|word| ipc::write(output, &word).is_err()) {
                            return Carried::Broken;
                        }
                    }
                    None => {} // Unloaded since, or left out.
                }
            }
            Ok(Out::File {
                run: asked,
                id,
                bytes,
            }) if asked == run => {
                let size = bytes.as_ref().map(|bytes| bytes.len() as u64);
                let written = ipc::write(output, &ToHost::File { id, size })
                    .and_then(|()| bytes.map_or(Ok(()), |bytes| ipc::write_bytes(output, &bytes)));
                if written.is_err() {
                    return Carried::Broken;
                }
            }
            Ok(Out::View(id)) => {
                if let Some(view) = super::view::view_for(host, id)
                    && ipc::write(output, &view).is_err()
                {
                    return Carried::Broken;
                }
            }
            Ok(Out::Seen(id)) => return carried(super::view::tell_seen(self, id, output)),
            Ok(Out::Sound) => return carried(ipc::write(output, &super::sound::sound_for(host))),
            Ok(Out::Hung {
                run: hung,
                resource,
                view,
            }) if hung == run => {
                if let Some(failure) = self.hung(&resource, view) {
                    return Carried::Ended(Ended::Failed(failure));
                }
            }
            // An earlier host's: its file or its hung page are nothing to this one.
            Ok(Out::File { .. } | Out::Hung { .. }) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Carried::Ended(Ended::Closed),
        }
        Carried::On
    }

    /// A page of `resource` stopped answering (the one over the screen, or the one drawn into
    /// the world as DUI `view`): it is held, and the host restarted without it. `None` when it
    /// was held already.
    fn hung(&self, resource: &str, view: Option<u32>) -> Option<Failure> {
        if let Some(view) = view {
            return crate::pages::dui::hold(view).then(|| {
                Failure::Other(format!(
                    "the page {resource} draws into the world (DUI {view}) stopped answering \
                     (its script does not return); it is left out from now on"
                ))
            });
        }
        let held = self.pages.lock().is_ok_and(|mut pages| {
            pages
                .get_mut(resource)
                .is_some_and(|shown| !std::mem::replace(&mut shown.held, true))
        });
        held.then(|| {
            Failure::Other(format!(
                "the page of {resource} stopped answering (its script does not return); it is \
                 left out until its resource sends it again"
            ))
        })
    }

    /// Pages that list sites came while this host has no network: once they stop coming, it is
    /// asked to quit, and the next one starts with it.
    pub(super) fn restart_for_pages(
        &self,
        host: &launch::Host,
        output: &mut impl Write,
        watch: &mut Watch,
        now: &Heard,
        started: Instant,
    ) -> Option<Ended> {
        if watch.arrivals.waiting() {
            if !self.wants_network() {
                // The pages that wanted it went.
                watch.arrivals = Arrivals::default();
            } else if restart_for_network(
                true,
                watch.network,
                &watch.arrivals,
                now.up.is_some(),
                started.elapsed(),
                Instant::now(),
            ) {
                // Asked to quit; ended if it does not (when `host` goes).
                if ipc::write(output, &ToHost::Quit).is_ok() && output.flush().is_ok() {
                    host.wait(QUIT);
                }
                return Some(Ended::Restart);
            }
        }
        None
    }
}
