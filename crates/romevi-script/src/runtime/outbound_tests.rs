// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `drain_into` against the `drain` it replaced: the same items in the same order, appended
//! after what the caller's buffer already holds.

use super::*;
use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
use std::{collections::BTreeMap, time::Duration};

/// A budget no tick of these small scripts runs out of.
const AMPLE_BUDGET: Duration = Duration::from_secs(3600);
/// The ticks each runtime runs before it is drained.
const TICKS: u64 = 3;

fn bundle(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        (
            "manifest.toml".to_owned(),
            b"scripts = ['main.lua']".to_vec(),
        ),
        ("main.lua".to_owned(), script.as_bytes().to_vec()),
    ]);
    CachedResource {
        info: ResourceInfo {
            name: name.into(),
            version_hash: version_hash(&files),
        },
        files,
    }
}

/// `Runtime::drain` before O-L2: a new list of the runtime's own queue, then each running
/// resource's, in name order.
fn reference_drain(runtime: &mut Runtime) -> Vec<Outbound> {
    let mut out: Vec<Outbound> = runtime.outgoing.drain(..).collect();
    for resource in runtime.resources.values() {
        if let Ok(mut state) = resource.state.lock() {
            out.extend(state.outgoing.drain(..));
        }
    }
    out
}

/// A runtime with output in its own queue (a stopped resource's) and in several resources'
/// queues, started out of name order.
fn busy() -> Runtime {
    let mut runtime = Runtime::new();
    let talker = |line: &str| {
        format!(
            "print('{line} starts') \
             Thread.Create(function() while true do Thread.Wait(0) print('{line}') end end)"
        )
    };
    for (name, line) in [("zulu", "z"), ("alpha", "a"), ("mike", "m")] {
        runtime.start(&bundle(name, &talker(line))).unwrap();
    }
    runtime
        .start(&bundle(
            "leaving",
            "print('here') Resource.OnStopping(function() print('gone') end)",
        ))
        .unwrap();
    runtime.stop("leaving").unwrap();
    for tick in 1..=TICKS {
        runtime.tick(Duration::from_millis(tick * 10), AMPLE_BUDGET);
    }
    runtime
}

fn shown(items: &[Outbound]) -> Vec<String> {
    items.iter().map(|item| format!("{item:?}")).collect()
}

#[test]
fn drain_into_appends_what_drain_returned() {
    let expected = reference_drain(&mut busy());
    assert!(expected.len() > TICKS as usize, "{expected:?}");
    let mut runtime = busy();
    let earlier = Outbound::Despawn { player: 7 };
    let mut buffer = vec![earlier.clone()];
    runtime.drain_into(&mut buffer);
    assert_eq!(shown(&buffer[..1]), shown(&[earlier]));
    assert_eq!(shown(&buffer[1..]), shown(&expected));
    assert_eq!(shown(&busy().drain()), shown(&expected));
    runtime.drain_into(&mut buffer);
    assert_eq!(
        buffer.len(),
        1 + expected.len(),
        "a second drain adds nothing"
    );
}
