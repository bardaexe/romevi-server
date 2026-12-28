// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reports to another server list, with a list on this PC standing in for it.
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread::JoinHandle,
};

use super::*;

fn read(value: &str) -> anyhow::Result<ServerList> {
    ServerList::read(&[(SERVER_LIST.to_owned(), value.to_owned())])
}

#[test]
fn the_portals_list_is_the_default_and_an_empty_address_is_none() {
    assert_eq!(ServerList::read(&[]).unwrap(), ServerList::Portal);
    assert_eq!(
        read("https://portal.romevi.net/").unwrap(),
        ServerList::Portal
    );
    assert_eq!(read("").unwrap(), ServerList::Nowhere);
    assert!(!ServerList::Portal.not_on_the_portal());
    assert!(ServerList::Nowhere.not_on_the_portal());
}

#[test]
fn another_list_is_https_or_near() {
    for url in [
        "https://list.example.com/servers",
        "https://list.example.com:8443/servers?token=x",
        "http://localhost:8080/servers",
        "http://127.0.0.1/servers",
        "http://192.168.1.5:80",
        "http://[::1]:8080/",
        "http://[fd00::5]/",
    ] {
        assert_eq!(read(url).unwrap(), ServerList::At(url.to_owned()), "{url}");
    }
    for url in [
        "list.example.com",
        "ftp://list.example.com",
        "http://list.example.com/servers",
        "http://8.8.8.8/",
        "http://localhost.example.com/",
        "http://127.0.0.1@list.example.com/",
        "https://name:word@list.example.com/",
        "https://",
        "https://list.example.com:0/",
        "https://list.example.com/#here",
        "https://list.example.com/a b",
        &format!("https://list.example.com/{}", "a".repeat(MAX_URL)),
    ] {
        let error = read(url).unwrap_err().to_string();
        assert!(error.contains("server_list under [network]"), "{url}");
    }
}

fn facts() -> Facts {
    Facts {
        info: Info {
            name: "Night Shift".into(),
            protocol: "42".into(),
            mode: "free-roam".into(),
            players: 3,
            capacity: 32,
            password: false,
            sign_in: true,
            launcher: true,
            public_key: Some("ab".repeat(32)),
            id: Some("00000000-0000-4000-8000-000000000001".into()),
        },
        key: "cd".repeat(32),
        build: Some(15),
        address: None,
        port: 46060,
        relayed: false,
        guard: None,
        every: Duration::from_secs(30),
    }
}

/// A list on this PC that answers one report after the other with these statuses; the thread
/// gives back each request as it came.
fn list(answers: Vec<&'static str>) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/servers", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for answer in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            // The body is one JSON object: it ends with its brace.
            while !request.ends_with(b"}") {
                let read = stream.read(&mut buffer).unwrap();
                assert!(read > 0, "the request ended early");
                request.extend_from_slice(&buffer[..read]);
            }
            let answer =
                format!("HTTP/1.1 {answer}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            stream.write_all(answer.as_bytes()).unwrap();
            requests.push(String::from_utf8(request).unwrap());
        }
        requests
    });
    (url, thread)
}

fn body(request: &str) -> Json {
    serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[test]
fn a_list_hears_of_the_server_and_of_its_end_and_of_no_player() {
    let (url, requests) = list(vec!["204 No Content", "200 OK"]);
    let reports = Reports::to(url).unwrap();
    reports.report(&facts());
    reports.close();
    // Nothing follows the end, and the end is said once.
    reports.report(&facts());
    reports.close();
    let requests = requests.join().unwrap();
    let running = body(&requests[0]);
    let run = running["run"].as_str().unwrap().to_owned();
    assert_eq!(
        running,
        json!({
            "format": 1, "state": "running", "run": run, "number": 1, "next_seconds": 30,
            "id": "00000000-0000-4000-8000-000000000001", "name": "Night Shift",
            "address": null, "port": 46060, "relayed": false, "key": "cd".repeat(32),
            "protocol": "42", "build": 15, "mode": "free-roam", "players": 3, "max_players": 32,
            "password": false, "sign_in": true, "launcher": true, "guard": "none",
        })
    );
    assert_eq!(
        body(&requests[1]),
        json!({ "format": 1, "state": "closed", "run": run, "number": 2 })
    );
    let head = requests[0].to_ascii_lowercase();
    assert!(
        !head.contains("authorization") && !head.contains("cookie"),
        "{head}"
    );
}

#[test]
fn behind_a_relay_the_report_names_the_relay_or_no_address() {
    let mut relayed = facts();
    relayed.relayed = true;
    relayed.address = Some("203.0.113.5:46070".parse().unwrap());
    let said = relayed.body("run", 1);
    assert_eq!(said["address"], "203.0.113.5");
    assert_eq!(said["port"], 46070);
    relayed.address = None;
    let said = relayed.body("run", 1);
    assert_eq!(
        (&said["address"], &said["relayed"]),
        (&Json::Null, &true.into())
    );
}

#[test]
fn a_redirect_is_not_followed_and_a_failing_list_is_only_noted() {
    let (elsewhere, never) = list(vec![]);
    let answer: &'static str =
        Box::leak(format!("302 Found\r\nlocation: {elsewhere}").into_boxed_str());
    let (url, requests) = list(vec![answer, "500 Internal Server Error", "200 OK"]);
    let reports = Reports::to(url).unwrap();
    let taken = |reports: &Reports| *reports.taken.lock().unwrap();
    for expected in [false, false, true] {
        reports.report(&facts());
        assert_eq!(taken(&reports), Some(expected));
    }
    assert_eq!(requests.join().unwrap().len(), 3);
    never.join().unwrap();
    // Nobody listens there any more: noted, and nothing else happens.
    reports.report(&facts());
    assert_eq!(taken(&reports), Some(false));
}
