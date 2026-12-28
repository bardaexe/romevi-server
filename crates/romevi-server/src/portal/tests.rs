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

fn report(relayed: bool) -> Report {
    Report {
        hostname: "Relayed".to_owned(),
        game_mode: "freeroam".to_owned(),
        version: "1".to_owned(),
        port: 46060,
        max_players: 8,
        key: "ab".repeat(32),
        relayed,
        unlisted: false,
    }
}

#[test]
fn a_relayed_server_runs_only_on_a_lease_that_says_relayed() {
    let older = lease(&json!({ "max_players": 8 })).unwrap();
    let newer = lease(&json!({ "max_players": 8, "relayed": true })).unwrap();
    assert!(!older.relayed && newer.relayed);
    let refused = honours_relays(&report(true), &older).unwrap_err();
    assert!(matches!(refused, PortalError::RelaysUnsupported));
    assert_eq!(
        refused.to_string(),
        "the portal does not support relays yet"
    );
    honours_relays(&report(true), &newer).unwrap();
    honours_relays(&report(false), &older).unwrap();
}

#[test]
fn a_relayed_server_says_so_and_names_its_relay_never_an_outside_port() {
    let session = session_body("instance", &report(true), 0);
    assert_eq!(session["relayed"], json!(true));
    assert_eq!(
        session_body("instance", &report(false), 0)["relayed"],
        json!(false)
    );
    let relay: std::net::SocketAddr = "203.0.113.7:46060".parse().unwrap();
    let behind = Reached {
        outside_port: None,
        relay: Some(relay),
    };
    let heartbeat = heartbeat_body("instance", (1, 8), &[], &behind);
    assert_eq!(heartbeat["relay"], json!("203.0.113.7:46060"));
    assert!(heartbeat["outside_port"].is_null());
    let direct = Reached {
        outside_port: Some(50000),
        relay: None,
    };
    let heartbeat = heartbeat_body("instance", (1, 8), &[], &direct);
    assert!(heartbeat["relay"].is_null());
    assert_eq!(heartbeat["outside_port"], json!(50000));
}

#[test]
fn only_a_server_on_another_list_asks_to_be_left_out() {
    let mut elsewhere = report(false);
    elsewhere.unlisted = true;
    assert_eq!(session_body("i", &elsewhere, 0)["unlisted"], json!(true));
    let usual = session_body("i", &report(false), 0);
    assert!(usual.get("unlisted").is_none(), "as before the setting");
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
    out.start_file("manifest.toml", options).unwrap();
    out.write_all(b"scripts = ['server.lua']").unwrap();
    out.start_file("server.lua", options).unwrap();
    out.write_all(b"print(1)").unwrap();
    let zip = out.finish().unwrap().into_inner();
    let files = unpack(&zip).unwrap();
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        ["manifest.toml", "server.lua"]
    );

    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    out.start_file("../escape.lua", options).unwrap();
    out.write_all(b"x").unwrap();
    assert!(unpack(&out.finish().unwrap().into_inner()).is_err());
}
