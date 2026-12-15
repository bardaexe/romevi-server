// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `ROMEVI_KEYLOGFILE`. Its own test binary: it changes the process environment.

#![cfg(feature = "server")]

mod common;

use std::time::Duration;

use common::*;
use romevi_quic::{Config, Endpoint, Trust, keylog};

fn handshake(server: Config, mut client: Config) {
    client.connect_timeout = Duration::from_secs(30);
    let identity = identity(1);
    let endpoint = Endpoint::server(loopback(), &identity, server).unwrap();
    serve_echo(&endpoint);
    let connection = Endpoint::client(loopback(), client)
        .unwrap()
        .connect(
            endpoint.local_addr().unwrap(),
            Trust::Key(identity.fingerprint()),
        )
        .expect("connect");
    let data = pattern(100);
    assert_eq!(
        echo_through(&connection, &data, Duration::from_secs(30)),
        data
    );
}

#[test]
fn keys_are_logged_only_with_the_variable_set() {
    let directory = std::env::temp_dir().join(format!("romevi-quic-keylog-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("keys.log");
    let _ = std::fs::remove_file(&file);

    // SAFETY: the only test in this binary; no other thread reads the environment yet.
    unsafe { std::env::remove_var(keylog::VARIABLE) };
    assert_eq!(keylog::path(), None);
    assert_eq!(Config::server().keylog, None);
    handshake(Config::server(), Config::game());
    assert!(!file.exists());

    // SAFETY: as above.
    unsafe { std::env::set_var(keylog::VARIABLE, &file) };
    assert_eq!(keylog::path().as_deref(), Some(file.as_path()));
    assert_eq!(
        keylog::warning(&file),
        format!(
            "TLS keys are written to {}; anyone with that file can read this server's traffic",
            file.display()
        )
    );
    handshake(Config::server(), Config::game());
    let text = std::fs::read_to_string(&file).expect("key log written");
    for label in [
        "CLIENT_HANDSHAKE_TRAFFIC_SECRET",
        "SERVER_HANDSHAKE_TRAFFIC_SECRET",
        "CLIENT_TRAFFIC_SECRET_0",
        "SERVER_TRAFFIC_SECRET_0",
    ] {
        // Both sides log the same secrets: two lines of each.
        let lines: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with(label))
            .collect();
        assert_eq!(lines.len(), 2, "{label} in\n{text}");
        let fields: Vec<&str> = lines[0].split(' ').collect();
        assert_eq!(fields.len(), 3);
        assert_eq!(fields[1].len(), 64, "client random");
        assert!(fields[2].chars().all(|c| c.is_ascii_hexdigit()));
    }
    let _ = std::fs::remove_dir_all(&directory);
}
