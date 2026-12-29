// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A join from another game runtime, where ROME VI is a mod: only as the only mod, and the server
//! hears which runtime it is. Nothing of it happens in ROME VI's own game client.

use std::sync::atomic::{AtomicU64, Ordering};

use romevi_abi::runtimes::Runtime;
use romevi_link::Connection;
use romevi_session::packet::{MAX_CHECK_FINDINGS, MAX_CHECK_TEXT, ToServer};

use crate::platform::launcher::{Link, Request};
use crate::platform::self_check::{self, Report};

/// Before a join: with another mod in the game it does not happen, and the player reads which. The
/// launcher hears it too.
pub(super) fn only_mod(link: &Link, counter: &AtomicU64) -> Result<(), String> {
    let Some(report) = self_check::report() else {
        return Ok(());
    };
    let Some(words) = report.refusal() else {
        return Ok(());
    };
    let request = Request::SelfCheck {
        loaders: report.loaders,
        viper: report.viper,
        vise: report.vise,
    };
    let number = counter.fetch_add(1, Ordering::AcqRel) + 1;
    if let Err(error) = link.request(number, &request) {
        tracing::info!("the launcher did not take what else is in the game: {error}");
    }
    Err(words)
}

/// After a join: the server hears which runtime this game runs in.
pub(super) fn tell(connection: &mut Connection) {
    let Some(runtime) = crate::platform::host::other_runtime() else {
        return;
    };
    let report = self_check::report().unwrap_or_default();
    if let Err(error) = connection.push(&packet(runtime, &report)) {
        tracing::info!("the server did not take the runtime's name: {error}");
    }
}

fn packet(runtime: &Runtime, report: &Report) -> ToServer {
    let cut = |text: String| text.chars().take(MAX_CHECK_TEXT).collect::<String>();
    ToServer::Check {
        runtime: cut(runtime.name()),
        build: cut(runtime.build.clone()),
        findings: report
            .findings()
            .into_iter()
            .take(MAX_CHECK_FINDINGS)
            .map(cut)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_abi::runtimes::own_client;

    #[test]
    fn the_server_hears_the_runtime_within_its_bounds() {
        let runtime = Runtime {
            description: own_client(),
            release: &own_client().releases[0],
            build: "0123456789ab".into(),
            known: false,
        };
        let report = Report {
            loaders: vec!["x".repeat(MAX_CHECK_TEXT * 2); MAX_CHECK_FINDINGS + 1],
            ..Report::default()
        };
        let ToServer::Check {
            runtime,
            build,
            findings,
        } = packet(&runtime, &report)
        else {
            panic!("another packet")
        };
        assert!(runtime.ends_with(&own_client().releases[0].version));
        assert_eq!(build, "0123456789ab");
        assert_eq!(findings.len(), MAX_CHECK_FINDINGS);
        assert_eq!(findings[0].chars().count(), MAX_CHECK_TEXT);
    }
}
