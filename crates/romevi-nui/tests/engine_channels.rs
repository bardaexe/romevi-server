// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The engine's channels stay inside the page host's process. Its own way makes a named pipe for
//! each, which the host's AppContainer refuses: a page that sent a request with a body ended its
//! script thread. The feature is one word in the manifest, so its loss would show in no build and
//! in no other test.

const MANIFEST: &str = include_str!("../Cargo.toml");

#[test]
fn the_engine_s_channels_are_kept_in_the_process() {
    let line = MANIFEST
        .lines()
        .find(|line| line.starts_with("ipc-channel ="))
        .expect("the host names the engine's channels");
    assert!(line.contains("\"force-inprocess\""), "{line}");
    let engine = MANIFEST
        .lines()
        .find(|line| line.starts_with("engine ="))
        .expect("the engine is a feature");
    assert!(
        engine.contains("dep:ipc-channel"),
        "without the dependency its feature does not reach the engine: {engine}"
    );
}
