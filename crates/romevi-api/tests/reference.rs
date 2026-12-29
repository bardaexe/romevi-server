// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The reference in `docs/api` is what the code makes: every class, member, command,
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

/// The starter server.toml and secrets.toml show every key a server reads, each under its own
/// table: set, or in a comment as it would be written. So an owner sees each one in their file.
#[test]
fn the_starters_show_every_key() {
    let root = romevi_api::root();
    let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
    let starters = [
        ("server.toml", read("server.example.toml")),
        ("secrets.toml", read("secrets.example.toml")),
        ("permissions.toml", read("permissions.example.toml")),
    ];
    let mut shown = std::collections::BTreeSet::new();
    for (name, text) in &starters {
        romevi_server::reference::check_config(name, text).unwrap();
        let mut table = String::new();
        for line in text.lines() {
            let line = line.trim_start().trim_start_matches("# ");
            if let Some(name) = line
                .strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
            {
                table = name.to_owned();
                shown.insert(table.clone());
            } else if let Some((key, _)) = line.split_once(" = ") {
                let dot = if table.is_empty() { "" } else { "." };
                shown.insert(format!("{table}{dot}{key}"));
            }
        }
    }
    let missing: Vec<String> = romevi_server::console::REGISTRY
        .places()
        .map(|place| place.to_string())
        .filter(|place| !shown.iter().any(|name| name.starts_with(place.as_str())))
        .collect();
    assert!(missing.is_empty(), "the starters do not show {missing:?}");
}

/// Every comment of a starter that is a key's line is one the server takes: uncommented, each
/// starter still reads.
#[test]
fn the_starters_read_with_every_comment_taken() {
    let root = romevi_api::root();
    for (name, example) in [
        ("server.toml", "server.example.toml"),
        ("permissions.toml", "permissions.example.toml"),
    ] {
        let text = std::fs::read_to_string(root.join(example)).unwrap();
        let toml = |line: &str| {
            let key = line.split(" = ").next().unwrap_or_default();
            let named = key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
            (named && line.contains(" = "))
                || line.starts_with('[')
                || line.starts_with("    \"")
                || line == "]"
        };
        let lines: Vec<&str> = text
            .lines()
            .map(|line| match line.trim_start().strip_prefix("# ") {
                Some(rest) if toml(rest) => rest,
                _ => line,
            })
            .collect();
        let text = lines.join("\n").replace("<portal account id>", "3f2a-77");
        romevi_server::reference::check_config(name, &text)
            .unwrap_or_else(|problems| panic!("{example}: {problems}\n{text}"));
    }
}
