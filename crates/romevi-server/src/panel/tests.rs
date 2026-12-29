// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the portal may do here, tried on a server's folder of the test's own.
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};

use super::desk::Desk;
use super::folder::{Folder, fingerprint};
use super::guard_tests::with;
use super::order::{By, Order, Outcome, Right, check};
use super::settings::{Control, Restarts};
use super::{edit, logs, template};
use crate::config::{SECRETS_FILE, Settings};
use crate::console::REGISTRY;

/// A server's folder with the starter files, removed at the end.
pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn new() -> Self {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("romevi-panel-{:x}", u64::from_le_bytes(random));
        let folder = std::env::temp_dir().join(name);
        Settings::initialize(&folder).unwrap();
        Self(folder.canonicalize().unwrap())
    }

    pub(super) fn desk(&self) -> Desk {
        Desk::of(&self.0.join("server.toml"), &REGISTRY).unwrap()
    }

    fn folder(&self) -> Folder {
        Folder::of(&self.0.join("server.toml"), &REGISTRY).unwrap()
    }

    pub(super) fn text(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn order(kind: &str, args: Value) -> Order {
    Order {
        id: "1".into(),
        kind: kind.into(),
        args,
        by: By {
            account: "0197f2c4-0000-7000-8000-000000000001".into(),
            name: "Ana".into(),
            owner: true,
            rights: Vec::new(),
        },
    }
}

pub(super) fn ask(desk: &Desk, kind: &str, args: Value) -> Outcome {
    desk.answer(&order(kind, args))
        .expect("the desk's own order")
}

pub(super) fn code(outcome: Outcome) -> &'static str {
    outcome.unwrap_err().code
}

fn everything() -> Control {
    Control::read(&[]).unwrap()
}

#[test]
fn an_order_needs_its_right_from_the_owner_and_from_the_server() {
    let mut asked = order("players.kick", json!({}));
    assert!(check(&asked, &everything()).is_ok());
    asked.by.owner = false;
    assert!(check(&asked, &everything()).is_err());
    asked.by.rights = vec!["view".into(), "players".into()];
    assert!(check(&asked, &everything()).is_ok());

    let mut control = everything();
    control.accounts = vec!["ben".into()];
    assert!(check(&asked, &control).is_err());
    control.accounts.push("ana".into());
    assert!(check(&asked, &control).is_ok());

    // What the server does not allow, the owner cannot do from the portal either.
    asked.by.owner = true;
    control.rights = vec![Right::View];
    assert_eq!(check(&asked, &control).unwrap_err().code, "not_allowed");
    control = everything();
    control.enabled = false;
    assert_eq!(check(&asked, &control).unwrap_err().code, "not_allowed");
}

#[test]
fn an_unknown_order_is_refused_whoever_gives_it() {
    for kind in ["", "players", "world.end", ".kick"] {
        assert!(
            check(&order(kind, json!({})), &everything()).is_err(),
            "{kind}"
        );
    }
}

#[test]
fn the_settings_of_control_and_restarts_read() {
    let set = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let control = Control::read(&[
        set("portal_control_rights", "view players"),
        set("portal_control_accounts", "ana ben"),
        set("portal_control_statistics", "off"),
    ])
    .unwrap();
    assert_eq!(control.rights, [Right::View, Right::Players]);
    assert_eq!(control.accounts, ["ana", "ben"]);
    assert!(control.enabled && !control.statistics);
    assert!(Control::read(&[set("portal_control_rights", "everything")]).is_err());

    let restarts = Restarts::read(&[set("restart_at", "17:30 05:00 05:00")]).unwrap();
    assert_eq!(restarts.at, [5 * 60, 17 * 60 + 30]);
    for wrong in ["5:00", "24:00", "12:60", "noon"] {
        assert!(
            Restarts::read(&[set("restart_at", wrong)]).is_err(),
            "{wrong}"
        );
    }
}

#[test]
fn only_the_servers_own_text_files_are_reached() {
    let scratch = Scratch::new();
    let folder = scratch.folder();
    for path in [
        "secrets.toml",
        "SECRETS.TOML",
        "../server.toml",
        "resources/../secrets.toml",
        "resources\\..\\secrets.toml",
        "C:/server.toml",
        "/etc/passwd.toml",
        "db/profiles.redb",
        "resources/one/tool.exe",
        "server.toml.",
        "secrets.toml::$DATA",
        "",
    ] {
        assert!(folder.place(path).is_err(), "{path}");
    }
    assert!(folder.place("resources/one/config.lua").is_ok());
    let listed = folder.list().unwrap();
    assert!(listed.iter().any(|file| file.path == "server.toml"));
    assert!(listed.iter().all(|file| file.path != SECRETS_FILE));
}

#[test]
fn a_file_is_written_only_when_it_is_good_and_still_the_one_read() {
    let scratch = Scratch::new();
    let desk = scratch.desk();
    let read = ask(&desk, "files.read", json!({ "path": "server.toml" })).unwrap();
    let (before, seen) = (read["text"].as_str().unwrap(), &read["seen"]);

    let wrong = format!("{before}\n[nonsense]\nkey = 1\n");
    let args = json!({ "path": "server.toml", "text": wrong, "seen": seen });
    assert_eq!(code(ask(&desk, "files.write", args)), "bad_order");
    assert_eq!(scratch.text("server.toml"), before);

    let good = before.replace("My ROME VI server", "Vice Nights");
    let args = json!({ "path": "server.toml", "text": good, "seen": seen });
    assert!(ask(&desk, "files.write", args.clone()).is_ok());
    assert_eq!(scratch.text("server.toml"), good);
    // It is not the text that was read any more.
    assert_eq!(code(ask(&desk, "files.write", args)), "changed");

    let kept = ask(&desk, "files.history", json!({ "path": "server.toml" })).unwrap();
    let at = kept["versions"][0]["at"].clone();
    let old = ask(
        &desk,
        "files.old",
        json!({ "path": "server.toml", "at": at }),
    )
    .unwrap();
    assert_eq!(old["text"].as_str(), Some(before));
}

#[test]
fn the_portal_never_changes_what_the_portal_may_do() {
    let scratch = Scratch::new();
    let desk = scratch.desk();
    let before = scratch.text("server.toml");
    for (key, value) in [("accounts", "[\"mallory\"]"), ("rights", "[\"view\"]")] {
        let args = json!({
            "path": "server.toml",
            "text": with(&before, "portal_control", key, value),
            "seen": fingerprint(&before),
        });
        assert_eq!(
            code(ask(&desk, "files.write", args)),
            "not_allowed",
            "{key}"
        );
    }
    // Through a file that server.toml includes, neither. What server.toml says itself counts
    // before that, so it is silent about it here.
    let before = before.replace("\nenabled = true", "\n# enabled = true");
    fs::write(scratch.0.join("server.toml"), &before).unwrap();
    let permissions = scratch.text("permissions.toml");
    let args = json!({
        "path": "permissions.toml",
        "text": format!("{permissions}\n[portal_control]\nenabled = false\n"),
        "seen": fingerprint(&permissions),
    });
    assert_eq!(code(ask(&desk, "files.write", args)), "not_allowed");
    assert_eq!(scratch.text("server.toml"), before);
}

#[test]
fn secrets_are_replaced_and_never_shown() {
    let scratch = Scratch::new();
    let desk = scratch.desk();
    let hidden = "a \"quoted\" pass\\word";
    let args = json!({ "table": "variables", "key": "db_password", "value": hidden });
    assert!(ask(&desk, "secrets.set", args).is_ok());
    let settings = Settings::look(&scratch.0.join("server.toml"), &REGISTRY).unwrap();
    let kept = settings
        .convars
        .iter()
        .find(|(name, _)| name == "db_password");
    assert_eq!(kept.map(|(_, value)| value.as_str()), Some(hidden));
    // The comments of the file are still there.
    assert!(
        scratch
            .text(SECRETS_FILE)
            .contains("# The server's secrets")
    );

    let listed = ask(&desk, "secrets.list", json!({})).unwrap();
    assert!(!listed.to_string().contains("quoted"));
    let secrets = listed["secrets"].as_array().unwrap();
    let license = secrets
        .iter()
        .find(|one| one["key"] == "license_key")
        .unwrap();
    assert_eq!(
        (&license["set"], &license["locked"]),
        (&json!(false), &json!(true))
    );

    let args = json!({ "table": "server", "key": "license_key", "value": "romevi_sk_x" });
    assert_eq!(code(ask(&desk, "secrets.set", args)), "not_allowed");
    let args = json!({ "table": "portal_control", "key": "enabled", "value": "x" });
    assert_eq!(code(ask(&desk, "secrets.set", args)), "missing");
}

#[test]
fn a_value_is_set_in_the_owners_text() {
    let text = "# top\n[a]\nx = 1 # one\n\n[a.b]\ny = \"two\"\n";
    let set = |table, key, value| edit::set(text, table, key, value).unwrap();
    assert_eq!(set("a", "x", "5"), text.replace("x = 1", "x = 5"));
    assert_eq!(set("a.b", "y", "\"z\""), text.replace("\"two\"", "\"z\""));
    assert_eq!(set("a", "w", "2"), text.replace("[a]\n", "[a]\nw = 2\n"));
    assert_eq!(set("c", "v", "3"), format!("{text}\n[c]\nv = 3\n"));
    assert!(edit::set(text, "a.x", "deeper", "1").is_err());
    assert_eq!(edit::tables(text, "a.b"), "[a.b]\ny = \"two\"\n");
    assert_eq!(
        edit::tables(text, "a"),
        text.strip_prefix("# top\n").unwrap()
    );
    assert_eq!(edit::tables(text, "c"), "");
}

#[test]
fn the_log_is_read_on_from_where_it_was_and_searched() {
    let scratch = Scratch::new();
    let logs_folder = scratch.0.join("logs");
    fs::create_dir_all(&logs_folder).unwrap();
    let day = logs_folder.join("2026-01-15.log");
    let first = "2026-01-15 10:00:00  info   player    Ana joined\n\
                 2026-01-15 10:00:01  error  script    it failed\n\tat line 3\n";
    fs::write(&day, first).unwrap();
    let batch = logs::follow(&scratch.0, None, std::time::Duration::ZERO);
    assert_eq!(batch.lines.len(), 2);
    assert_eq!(batch.lines[1].message, "it failed\nat line 3");

    // A line that is not whole yet waits.
    let mut file = fs::OpenOptions::new().append(true).open(&day).unwrap();
    file.write_all(b"2026-01-15 10:00:02  info   player    Ben jo")
        .unwrap();
    let nothing = logs::follow(&scratch.0, Some(&batch.cursor), std::time::Duration::ZERO);
    assert!(nothing.lines.is_empty());
    file.write_all(b"ined\n").unwrap();
    let more = logs::follow(&scratch.0, Some(&nothing.cursor), std::time::Duration::ZERO);
    assert_eq!(more.lines[0].message, "Ben joined");

    // The next day's file follows.
    let next = "2026-01-16 00:00:00  info   server    a new day\n";
    fs::write(logs_folder.join("2026-01-16.log"), next).unwrap();
    let after = logs::follow(&scratch.0, Some(&more.cursor), std::time::Duration::ZERO);
    assert_eq!(after.lines[0].message, "a new day");

    let wanted = logs::Search {
        text: "JOINED".into(),
        ..Default::default()
    };
    let (found, more) = logs::search(&scratch.0, &wanted);
    let names: Vec<&str> = found.iter().map(|line| line.message.as_str()).collect();
    assert_eq!((names, more), (vec!["Ben joined", "Ana joined"], false));
    assert_eq!(logs::days(&scratch.0), ["2026-01-16", "2026-01-15"]);
    let newest = logs::Search {
        most: Some(1),
        ..Default::default()
    };
    let (found, more) = logs::search(&scratch.0, &newest);
    assert_eq!((found[0].message.as_str(), more), ("a new day", true));
    // Those days are long over.
    let lately = logs::Search {
        days: Some(1),
        ..Default::default()
    };
    assert!(logs::search(&scratch.0, &lately).0.is_empty());
}

#[test]
fn a_recording_is_read_by_its_own_name_alone() {
    let scratch = Scratch::new();
    let desk = scratch.desk();
    let folder = scratch.0.join("profiles");
    fs::create_dir_all(&folder).unwrap();
    let name = "20260115-100000.speedscope.json";
    fs::write(folder.join(name), "{}").unwrap();
    fs::write(scratch.0.join("1.speedscope.json"), "{}").unwrap();
    let read = |name: &str| ask(&desk, "profiler.read", json!({ "name": name, "at": 0 }));
    let piece = read(name).unwrap();
    assert_eq!((&piece["bytes"], &piece["size"]), (&json!(2), &json!(2)));
    for wrong in [
        "../1.speedscope.json",
        "2.speedscope.json",
        "secrets.toml",
        "",
    ] {
        assert_eq!(code(read(wrong)), "missing", "{wrong}");
    }
    assert_eq!(Right::needed("profiler.read"), Some(Right::Settings));
}

/// The examples the built-in templates need, as folders with a manifest.
fn with_examples(scratch: &Scratch) {
    let examples = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/resources/[examples]"
    );
    for entry in fs::read_dir(examples).unwrap().flatten() {
        let folder = scratch
            .0
            .join("resources/[examples]")
            .join(entry.file_name());
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("manifest.toml"), "").unwrap();
    }
}

#[test]
fn every_built_in_template_sets_a_server_up() {
    let shown = template::BUILT_IN.map(|(id, _)| id);
    for id in shown {
        let scratch = Scratch::new();
        with_examples(&scratch);
        let desk = scratch.desk();
        let look = ask(&desk, "setup.look", json!({})).unwrap();
        let all = look["templates"].as_array().unwrap();
        let one = all.iter().find(|one| one["id"] == id).unwrap();
        assert_eq!(one["missing"], json!([]), "{id}");
        let args = json!({
            "template": id,
            "checksum": one["checksum"],
            "name": "Vice \"Nights\"",
            "max_players": 12,
        });
        ask(&desk, "setup.apply", args).unwrap();
        let config = scratch.0.join("server.toml");
        let settings = Settings::look(&config, &REGISTRY).unwrap();
        assert_eq!(settings.hostname.as_deref(), Some("Vice \"Nights\""));
        assert_eq!(settings.capacity, Some(12));
        assert_eq!(settings.starts[0], "spawnmanager");
        // Where it listens stays the server's own.
        assert_eq!(settings.listen().to_string(), "127.0.0.1:46060");
        assert!(
            scratch
                .0
                .join("resources/spawnmanager/server.lua")
                .is_file()
        );
        // The resources to start are all there.
        let there = |name: &String| {
            ["resources", "resources/[examples]"]
                .iter()
                .any(|folder| scratch.0.join(folder).join(name).is_dir())
        };
        assert!(settings.starts.iter().all(there), "{id}");
    }
}

pub(super) fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in files {
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(*name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

pub(super) fn upload(desk: &Desk, zip: &[u8]) -> Outcome {
    let (first, rest) = zip.split_at(zip.len() / 2);
    let piece = |at: usize, bytes: &[u8], last: bool| json!({ "template": "abc", "at": at, "data": BASE64.encode(bytes), "last": last });
    ask(desk, "setup.upload", piece(0, first, false))?;
    ask(desk, "setup.upload", piece(first.len(), rest, true))
}

#[test]
fn a_template_of_others_is_looked_at_before_it_is_used() {
    let scratch = Scratch::new();
    let desk = scratch.desk();
    let zip = zip_of(&[
        ("mine/template.toml", "name = \"Mine\"\n"),
        ("mine/server.toml", "[resources]\nstart = [\"one\"]\n"),
        (
            "mine/resources/one/manifest.toml",
            "scripts = [\"server.lua\"]\n",
        ),
        ("mine/resources/one/server.lua", "print('hello')\n"),
    ]);
    let shown = upload(&desk, &zip).unwrap()["template"].clone();
    assert_eq!(shown["name"], "Mine");
    // Nothing of it counts yet.
    assert!(!scratch.0.join("resources/one").exists());
    let args = json!({ "template": "abc", "path": "resources/one/server.lua" });
    let file = ask(&desk, "setup.file", args).unwrap();
    assert_eq!(file["text"], "print('hello')\n");

    let args = json!({ "template": "abc", "checksum": "another" });
    assert_eq!(code(ask(&desk, "setup.apply", args)), "changed");
    let args = json!({ "template": "abc", "checksum": shown["checksum"] });
    ask(&desk, "setup.apply", args).unwrap();
    assert!(scratch.0.join("resources/one/server.lua").is_file());
}

#[test]
fn a_template_that_reaches_too_far_is_refused() {
    let about = ("template.toml", "name = \"Mine\"\n");
    let config = ("server.toml", "[server]\nname = \"x\"\n");
    for (bad, why) in [
        (("../evil.lua", "x"), "outside"),
        (("resources/one/tool.exe", "x"), "a program"),
        (
            ("resources/one/..\\..\\evil.lua", "x"),
            "outside on Windows",
        ),
    ] {
        let scratch = Scratch::new();
        let refused = upload(&scratch.desk(), &zip_of(&[about, config, bad]));
        assert_eq!(code(refused), "bad_order", "{why}");
        assert!(!scratch.0.join("panel/templates/abc").exists(), "{why}");
    }
    for table in [
        "[network]\nlisten = \"0.0.0.0:1\"\n",
        "[portal_control]\nenabled = true\n",
    ] {
        let scratch = Scratch::new();
        let desk = scratch.desk();
        let before = scratch.text("server.toml");
        let shown = upload(&desk, &zip_of(&[about, ("server.toml", table)])).unwrap();
        let args = json!({ "template": "abc", "checksum": shown["template"]["checksum"] });
        assert_eq!(
            code(ask(&desk, "setup.apply", args)),
            "bad_order",
            "{table}"
        );
        assert_eq!(scratch.text("server.toml"), before);
    }
}
