// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The reference in `docs/api` is what the code makes: every class, member, event, command,
//! setting and manifest key the code has is described and nothing described is gone (the
//! generator fails otherwise), every example compiles, and the committed files match.

#[test]
fn docs_api_is_what_the_code_makes() {
    let root = romevi_api::root();
    let files = romevi_api::generate(&root).unwrap_or_else(|error| panic!("{error:#}"));
    let differences = romevi_api::differences(&root, &files).unwrap();
    assert!(
        differences.is_empty(),
        "{}\nrun `cargo run -p romevi-api` and commit docs/api",
        differences.join("\n")
    );

    // Every id is one entry's, and of a kind the file lists.
    let api: serde_json::Value = serde_json::from_str(&files["romevi-api.json"]).unwrap();
    let schema: serde_json::Value = serde_json::from_str(romevi_api::SCHEMA).unwrap();
    assert_eq!(
        api["schema_version"],
        schema["properties"]["schema_version"]["const"]
    );
    let kinds = api["id_kinds"].as_object().unwrap();
    let mut ids = std::collections::BTreeSet::new();
    let members: Vec<&serde_json::Value> = api["classes"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|class| {
            ["functions", "methods", "properties", "hooks"]
                .into_iter()
                .map(move |list| &class[list])
        })
        .collect();
    let lists = [
        &api["classes"],
        &api["shapes"],
        &api["reasons"],
        &api["globals"],
        &api["page"],
        &api["events"],
        &api["commands"],
        &api["settings"],
        &api["convars"],
        &api["manifest"],
        &api["aces"],
        &api["principals"],
        &api["natives"]["entries"],
    ];
    for entry in lists
        .iter()
        .chain(&members)
        .flat_map(|list| list.as_array().unwrap())
    {
        let id = entry["id"].as_str().unwrap();
        let kind = id
            .strip_prefix("ref:")
            .and_then(|rest| rest.split_once('/'))
            .map(|(kind, _)| kind)
            .unwrap_or_else(|| panic!("`{id}` is not ref:<kind>/<name>"));
        assert!(kinds.contains_key(kind), "`{id}`: no id kind `{kind}`");
        assert!(ids.insert(id.to_owned()), "`{id}` names two entries");
    }
}

/// Rule 4 of the reference: every example follows the brief (docs/design/SCRIPT-API.md, section
/// 10) and starts as a resource of its own without an error; with `examples::COVERAGE` on, every
/// class, function, method and hook has one.
#[test]
fn every_example_follows_the_brief_and_starts() {
    let root = romevi_api::root();
    let report = romevi_api::examples::check_all(&root).unwrap_or_else(|error| panic!("{error:#}"));
    if let Err(error) = report.result() {
        panic!("{error:#}");
    }
}

/// The starter server.cfg (`server.cfg.example`, written on a server's first run) shows every
/// setting a server reads, so an owner sees each one in their own file.
#[test]
fn the_starter_server_cfg_has_every_setting() {
    let root = romevi_api::root();
    let files = romevi_api::generate(&root).unwrap_or_else(|error| panic!("{error:#}"));
    let api: serde_json::Value = serde_json::from_str(&files["romevi-api.json"]).unwrap();
    let starter = std::fs::read_to_string(root.join("server.cfg.example")).unwrap();
    let lines: Vec<&str> = starter
        .lines()
        .map(|line| line.trim_start_matches('#').trim())
        .collect();
    let shows = |words: &[&str]| {
        lines.iter().any(|line| {
            let mut tokens = line.split_whitespace();
            words.iter().all(|word| tokens.next() == Some(word))
        })
    };
    let mut missing = Vec::new();
    for setting in api["settings"].as_array().unwrap() {
        if setting["status"] != "active" {
            continue;
        }
        let name = setting["id"]
            .as_str()
            .unwrap()
            .trim_start_matches("ref:setting/");
        if !shows(&["set", name]) {
            missing.push(format!("set {name}"));
        }
    }
    for command in api["commands"].as_array().unwrap() {
        let name = command["id"]
            .as_str()
            .unwrap()
            .trim_start_matches("ref:command/");
        let in_cfg = command["contexts"]
            .as_array()
            .is_some_and(|contexts| contexts.iter().any(|c| c == "server.cfg"));
        // Settings are shown as `set <name>`; the ACE commands belong to permissions.cfg;
        // `endpoint_add_tcp` is the old name of `endpoint_add_udp`, read with a warning.
        let elsewhere = [
            "set",
            "endpoint_add_tcp",
            "add_ace",
            "remove_ace",
            "add_principal",
            "remove_principal",
            "start",
        ];
        if in_cfg && command["status"] == "active" && !elsewhere.contains(&name) && !shows(&[name])
        {
            missing.push(name.to_owned());
        }
    }
    assert!(
        missing.is_empty(),
        "server.cfg.example does not show: {}",
        missing.join(", ")
    );
}
