// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use serde_json::{Value, json};

use super::assets::*;
use super::client::*;
use super::lease::*;

#[test]
fn configuration_is_checked() {
    assert!(Portal::new("https://portal.example.com/", "romevi_sk_abc").is_ok());
    assert!(Portal::new("http://127.0.0.1:8080", "romevi_sk_abc").is_ok());
    assert!(Portal::new("http://portal.example.com", "romevi_sk_abc").is_err());
    assert!(Portal::new("ftp://portal.example.com", "romevi_sk_abc").is_err());
    assert!(Portal::new("https://portal.example.com", "not-a-key").is_err());
}

#[test]
fn refusals_are_classified() {
    assert!(matches!(
        refusal(409, br#"{"error":{"code":"license_in_use","message":"x"}}"#),
        PortalError::InUse
    ));
    assert!(matches!(
        refusal(409, br#"{"error":{"code":"lease_lost","message":"x"}}"#),
        PortalError::LeaseLost
    ));
    assert!(matches!(
        refusal(503, b"gateway"),
        PortalError::Unavailable(_)
    ));
    assert!(matches!(
        refusal(
            401,
            br#"{"error":{"code":"license_invalid","message":"x"}}"#
        ),
        PortalError::Refused { status: 401, .. }
    ));
}

#[test]
fn the_lease_names_the_server_id_when_it_is_one() {
    let base = json!({ "max_players": 8, "owner_id": "0193b3f2-7c1a-7d2e-9f00-1234567890ab" });
    let with = |id: Value| {
        let mut reply = base.clone();
        reply["server_id"] = id;
        lease(&reply).unwrap().server_id
    };
    assert_eq!(lease(&base).unwrap().server_id, None);
    assert_eq!(
        with(json!("0193B3F2-7C1A-7D2E-9F00-1234567890AB")).as_deref(),
        Some("0193b3f2-7c1a-7d2e-9f00-1234567890ab")
    );
    for bad in [json!("not-a-uuid"), json!(""), json!(7), json!(null)] {
        assert_eq!(with(bad.clone()), None, "{bad}");
    }
}

#[test]
fn instance_ids_are_uuids() {
    let id = instance_id();
    assert_eq!(id.len(), 36);
    assert_eq!(&id[14..15], "4");
    assert_ne!(id, instance_id());
}

#[test]
fn packages_unpack_within_limits() {
    use std::io::Write;
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    out.start_file("manifest.lua", options).unwrap();
    out.write_all(b"script 'server.lua'").unwrap();
    out.start_file("server.lua", options).unwrap();
    out.write_all(b"print(1)").unwrap();
    let zip = out.finish().unwrap().into_inner();
    let files = unpack(&zip).unwrap();
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        ["manifest.lua", "server.lua"]
    );

    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    out.start_file("../escape.lua", options).unwrap();
    out.write_all(b"x").unwrap();
    assert!(unpack(&out.finish().unwrap().into_inner()).is_err());
}
