// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::{speedscope::SCHEMA, *};
use romevi_pluto::record::{Function, Node};
use std::time::Duration;

fn function(name: &str, source: &str, line: i32) -> Function {
    Function {
        name: name.into(),
        source: source.into(),
        line,
    }
}

fn node(parent: Option<u32>, function: u32, calls: u64, micros: u64) -> Node {
    Node {
        parent,
        function,
        calls,
        own: Duration::from_micros(micros),
    }
}

fn bank() -> ResourceRecording {
    ResourceRecording {
        resource: "bank".into(),
        recorded: Recorded {
            functions: vec![
                function("", "@bank/server/main.lua", 0),
                function("pay", "@bank/server/main.lua", 12),
                function("Query", "=api/database", 40),
                function("sql", "=[C]", -1),
                function("", "@bank/server/main.lua", 30),
            ],
            nodes: vec![
                node(None, 0, 1, 10),
                node(Some(0), 1, 4, 20),
                node(Some(1), 2, 4, 5),
                node(Some(2), 3, 4, 300),
                node(None, 4, 2, 7),
                node(Some(4), 1, 2, 11),
            ],
            cut: false,
        },
    }
}

#[test]
fn the_costliest_functions_come_first_with_all_their_calls() {
    let costs = costliest(&[bank()], 3);
    let shown: Vec<_> = costs
        .iter()
        .map(|cost| {
            (
                cost.function.as_str(),
                cost.file.as_str(),
                cost.line,
                cost.calls,
                cost.own_micros,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("sql", "", 0, 4, 300),
            ("pay", "server/main.lua", 12, 6, 31),
            ("server/main.lua", "server/main.lua", 0, 1, 10),
        ]
    );
}

#[test]
fn the_file_opens_and_closes_every_place_in_order() {
    let mut out = Vec::new();
    write_speedscope(&[bank(), bank()], "test", &mut out).unwrap();
    let file: serde_json::Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(file["$schema"], SCHEMA);
    let frames = file["shared"]["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 10);
    assert_eq!(frames[1]["file"], "bank/server/main.lua");
    assert_eq!(frames[4]["name"], "(function)");
    assert!(frames[3].get("file").is_none() && frames[3].get("line").is_none());
    for profile in file["profiles"].as_array().unwrap() {
        assert_eq!(profile["type"], "evented");
        assert_eq!(profile["endValue"], 353.0);
        let mut open = Vec::new();
        let mut last = 0.0;
        for step in profile["events"].as_array().unwrap() {
            let at = step["at"].as_f64().unwrap();
            assert!(at >= last);
            last = at;
            let frame = step["frame"].as_u64().unwrap();
            assert!((frame as usize) < frames.len());
            if step["type"] == "O" {
                open.push(frame);
            } else {
                assert_eq!(open.pop(), Some(frame), "closed in the order opened");
            }
        }
        assert!(open.is_empty());
    }
    assert_eq!(file["functions"].as_array().unwrap().len(), 10);
}

#[test]
fn many_resources_share_the_places() {
    assert_eq!(limits(1).nodes, NODES_EACH);
    assert_eq!(limits(100).nodes, NODES_TOGETHER / 100);
    assert_eq!(limits(0).nodes, NODES_EACH);
}
