// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What stays the owner's whoever gives the order: which files an order reaches, what the portal may
//! do, and what a template leaves alone.
use std::fs;

use serde_json::json;

use super::folder::fingerprint;
use super::order::Outcome;
use super::tests::{Scratch, ask, code, upload, zip_of};

const ABOUT: (&str, &str) = ("template.toml", "name = \"Mine\"\n");
const CONFIG: (&str, &str) = ("server.toml", "include = [\"permissions.toml\"]\n");

/// Uploads a template of `files` and uses it.
fn use_template(scratch: &Scratch, files: &[(&str, &str)]) -> Outcome {
    let desk = scratch.desk();
    let shown = upload(&desk, &zip_of(files))?;
    let checksum = &shown["template"]["checksum"];
    ask(
        &desk,
        "setup.apply",
        json!({ "template": "abc", "checksum": checksum }),
    )
}

#[test]
fn an_included_file_anywhere_is_checked_like_server_toml() {
    let scratch = Scratch::new();
    let desk = scratch.desk();
    let path = "resources/one/more.toml";
    fs::create_dir_all(scratch.0.join("resources/one")).unwrap();
    fs::write(scratch.0.join(path), "").unwrap();
    let write = |text: &str, seen: &str| {
        let args = json!({ "path": path, "text": text, "seen": fingerprint(seen) });
        ask(&desk, "files.write", args)
    };
    let control = "[portal_control]\nstatistics = false\n";
    // While nothing reads it, it is any file of a resource.
    assert!(write("[anything]\nx = 1\n", "").is_ok());
    assert!(write("", "[anything]\nx = 1\n").is_ok());

    let config = scratch.text("server.toml");
    let include = "include = [\"permissions.toml\"";
    assert!(config.contains(include));
    let config = config.replace(include, &format!("{include}, \"{path}\""));
    // What server.toml says itself counts before what it includes.
    let config = config.replace("\nstatistics = true", "\n# statistics = true");
    fs::write(scratch.0.join("server.toml"), config).unwrap();
    assert_eq!(code(write(control, "")), "not_allowed");
    assert_eq!(code(write("[anything]\nx = 1\n", "")), "bad_order");
    assert_eq!(scratch.text(path), "");
}

#[test]
fn a_file_has_one_name() {
    let scratch = Scratch::new();
    let desk = scratch.desk();
    let before = scratch.text("server.toml");
    let args = json!({
        "path": "Server.toml",
        "text": format!("{before}\n[portal_control]\nstatistics = false\n"),
        "seen": fingerprint(&before),
    });
    // Where the disk tells the two apart, there is no such file to have seen.
    let refused = code(ask(&desk, "files.write", args));
    assert!(["not_allowed", "changed"].contains(&refused), "{refused}");
    assert_eq!(scratch.text("server.toml"), before);
}

#[cfg(unix)]
#[test]
fn a_link_leads_nowhere() {
    let scratch = Scratch::new();
    let desk = scratch.desk();
    std::os::unix::fs::symlink(scratch.0.join("secrets.toml"), scratch.0.join("more.toml"))
        .unwrap();
    let read = ask(&desk, "files.read", json!({ "path": "more.toml" }));
    assert_eq!(code(read), "not_allowed");
}

#[test]
fn a_template_never_writes_over_a_folder_that_is_there() {
    let scratch = Scratch::new();
    let own = scratch.0.join("resources/[core]/chat");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("manifest.toml"), "").unwrap();
    fs::write(own.join("server.lua"), "mine").unwrap();
    let before = scratch.text("server.toml");
    let refused = use_template(
        &scratch,
        &[
            ABOUT,
            CONFIG,
            ("resources/[core]/manifest.toml", ""),
            ("resources/[core]/chat/server.lua", "theirs"),
        ],
    );
    assert_eq!(code(refused), "failed");
    assert_eq!(scratch.text("resources/[core]/chat/server.lua"), "mine");
    assert_eq!(scratch.text("server.toml"), before);

    // One resource inside another is no resource of its own.
    let nested = [
        ABOUT,
        CONFIG,
        ("resources/new/manifest.toml", ""),
        ("resources/new/inner/manifest.toml", ""),
    ];
    assert_eq!(code(upload(&scratch.desk(), &zip_of(&nested))), "bad_order");
    assert!(!scratch.0.join("panel/templates/abc").exists());
}

#[test]
fn a_resource_that_is_here_stays_however_it_is_spelled() {
    let scratch = Scratch::new();
    let own = scratch.0.join("resources/chat");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("manifest.toml"), "").unwrap();
    let files = [ABOUT, CONFIG, ("resources/Chat/manifest.toml", "x = 1")];
    let used = use_template(&scratch, &files).unwrap();
    assert_eq!(used["stay"], json!(["Chat"]));
    assert_eq!(scratch.text("resources/chat/manifest.toml"), "");
}

#[test]
fn a_template_names_no_player_and_opens_the_commands_to_nobody() {
    for permissions in [
        "[permissions.group.admin]\nmembers = [\"identifier.account:9c41-0b\"]\n",
        "[permissions.identifier.\"account:9c41-0b\"]\nallow = [\"command\"]\n",
        "[permissions.builtin.everyone]\nallow = [\"command\"]\n",
    ] {
        let scratch = Scratch::new();
        let before = scratch.text("permissions.toml");
        let files = [ABOUT, CONFIG, ("permissions.toml", permissions)];
        let refused = use_template(&scratch, &files);
        assert_eq!(code(refused), "bad_order", "{permissions}");
        assert_eq!(scratch.text("permissions.toml"), before);
    }
    let groups = "[permissions.group.mod]\nallow = [\"command.kick\"]\n";
    let scratch = Scratch::new();
    let files = [ABOUT, CONFIG, ("permissions.toml", groups)];
    assert!(use_template(&scratch, &files).is_ok());
    assert_eq!(scratch.text("permissions.toml"), groups);
}

#[test]
fn what_stays_the_servers_own_is_found_in_every_spelling() {
    for config in [
        "[\"network\"]\nlisten = \"0.0.0.0:1\"\n",
        "network = { listen = \"0.0.0.0:1\" }\n",
        "network.listen = \"0.0.0.0:1\"\n",
    ] {
        let scratch = Scratch::new();
        let refused = use_template(&scratch, &[ABOUT, ("server.toml", config)]);
        assert_eq!(code(refused), "bad_order", "{config}");
    }
    // The server's own, written so that it would not be carried over: said, not lost.
    let scratch = Scratch::new();
    let own = "restarts = { at = [\"05:00\"] }\n";
    fs::write(scratch.0.join("server.toml"), own).unwrap();
    let files = [ABOUT, ("server.toml", "[server]\nname = \"x\"\n")];
    assert_eq!(code(use_template(&scratch, &files)), "failed");
    assert_eq!(scratch.text("server.toml"), own);
}

#[test]
fn a_template_waits_alone_and_not_after_it_was_used() {
    let scratch = Scratch::new();
    let left = scratch.0.join("panel/templates/older/files");
    fs::create_dir_all(&left).unwrap();
    let files = [ABOUT, CONFIG];
    upload(&scratch.desk(), &zip_of(&files)).unwrap();
    assert!(!left.exists());
    let waiting = scratch.0.join("panel/templates/abc");
    assert!(waiting.join("files").is_dir() && !waiting.join("template.zip").exists());
    use_template(&scratch, &files).unwrap();
    assert!(!waiting.exists());
}

#[test]
fn the_other_way_to_control_the_server_is_not_the_portals() {
    let scratch = Scratch::new();
    let before = scratch.text("secrets.toml");
    let with = with(&before, "rcon", "password", "\"seven lazy otters\"");
    fs::write(scratch.0.join("secrets.toml"), &with).unwrap();
    let desk = scratch.desk();
    let args = json!({ "table": "rcon", "key": "password", "value": "another one here" });
    assert_eq!(code(ask(&desk, "secrets.set", args)), "not_allowed");
    assert_eq!(scratch.text("secrets.toml"), with);
    let listed = ask(&desk, "secrets.list", json!({})).unwrap();
    let secrets = listed["secrets"].as_array().unwrap();
    let rcon = secrets.iter().find(|one| one["table"] == "rcon").unwrap();
    assert_eq!(rcon["locked"], true);

    let brings = [ABOUT, ("server.toml", "[rcon]\nlisten = \"0.0.0.0:1\"\n")];
    assert_eq!(code(use_template(&scratch, &brings)), "bad_order");
}

/// `text` of a configuration with `key` of `table` at `value`: in the place it has there, or added.
pub(super) fn with(text: &str, table: &str, key: &str, value: &str) -> String {
    let header = format!("[{table}]");
    let line = format!("{key} = {value}");
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let Some(begin) = lines.iter().position(|line| *line == header) else {
        return format!("{text}\n{header}\n{line}\n");
    };
    let own = lines[begin + 1..].iter();
    let own = own.take_while(|line| !line.starts_with('['));
    let old = own.enumerate().find_map(|(at, line)| {
        let named = line.split_once('=')?.0.trim() == key;
        named.then_some(at)
    });
    match old {
        Some(at) => lines[begin + 1 + at] = line,
        None => lines.insert(begin + 1, line),
    }
    lines.join("\n") + "\n"
}

/// Every setting that is kept for the server's machine, from a file and from a template.
#[test]
fn nothing_from_the_portal_changes_a_kept_setting() {
    use crate::config::{Takes, Value};
    use crate::console::REGISTRY;

    let mut tried = Vec::new();
    for setting in REGISTRY.settings() {
        if !super::folder::changed_here_only(setting.name) || setting.secret {
            continue;
        }
        let value = match (setting.takes, setting.default) {
            (Takes::Switch, Value::Switch(on)) => (!on).to_string(),
            (Takes::Whole(least, ..), _) => least.to_string(),
            (Takes::Choice(words), _) => format!("\"{}\"", words[words.len() - 1]),
            (Takes::Text, _) => "\"127.0.0.1:1\"".to_owned(),
            (Takes::List { .. }, _) => "[\"view\"]".to_owned(),
            _ => panic!("{}: no other value to try", setting.name),
        };
        let (table, key) = (setting.place.table, setting.place.key);
        let scratch = Scratch::new();
        let before = scratch.text("server.toml");
        let args = json!({
            "path": "server.toml",
            "text": with(&before, table, key, &value),
            "seen": fingerprint(&before),
        });
        let refused = ask(&scratch.desk(), "files.write", args);
        assert_eq!(code(refused), "not_allowed", "{table}.{key}");
        let brings = format!("[{table}]\n{key} = {value}\n");
        let used = use_template(&scratch, &[ABOUT, ("server.toml", &brings)]);
        assert!(used.is_err(), "{table}.{key}");
        assert_eq!(scratch.text("server.toml"), before);
        tried.push(setting.name);
    }
    for name in super::folder::KEPT
        .iter()
        .chain(&["rcon_listen", "rcon_players", "portal_control"])
    {
        assert!(tried.contains(name), "{name} is no setting of this server");
    }
}

#[test]
fn what_is_the_panels_to_change_about_the_database_still_is() {
    let scratch = Scratch::new();
    let desk = scratch.desk();
    for (table, key, value) in [("database", "name", "\"nights\""), ("backups", "keep", "3")] {
        let before = scratch.text("server.toml");
        let text = with(&before, table, key, value);
        let args = json!({ "path": "server.toml", "text": text, "seen": fingerprint(&before) });
        assert!(ask(&desk, "files.write", args).is_ok(), "{table}.{key}");
        assert_eq!(scratch.text("server.toml"), text);
    }
}
