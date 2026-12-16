// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::{assemble, type_names};
use crate::{
    build::Problems,
    docs::{DocFile, Loaded},
};
use romevi_script::reference::ClassRecord;
use std::collections::BTreeMap;

const DOC: &str = r#"
[[reason]]
name = "gone"
summary = "The object no longer exists."

[[shape]]
name = "SpawnOptions"
summary = "Where to spawn."
fields = [{ name = "heading", type = "number", optional = true, doc = "Degrees." }]

[[class]]
name = "Widget"
kind = "class"
summary = "A thing."

[[class.property]]
name = "Name"
type = "string"
summary = "Its name."

[[class.function]]
name = "Get"
summary = "Finds one."
params = [{ name = "id", type = "integer" }]
returns = [{ type = "Widget?" }]

[[class.method]]
name = "Spawn"
summary = "Spawns it."
params = [{ name = "options", type = "SpawnOptions", optional = true }]
returns = [{ type = "boolean" }, { type = "reason?" }]
reasons = ["gone"]

[[class.hook]]
name = "OnMoved"
asks = false
summary = "When one moves."
args = [{ name = "widget", type = "Widget" }]

[[class]]
name = "Vector9"
kind = "value"
summary = "A value."
operators = [{ op = "add", with = "Vector9", returns = "Vector9" }]
call = { summary = "Makes one.", params = [{ name = "x", type = "number" }], returns = [{ type = "Vector9" }] }

[[class.property]]
name = "x"
type = "number"
summary = "X."
"#;

fn files(text: &str) -> Vec<Loaded> {
    vec![Loaded {
        path: "test.api.toml".into(),
        doc: toml::from_str::<DocFile>(text).unwrap(),
    }]
}

fn record() -> Vec<ClassRecord> {
    vec![
        ClassRecord {
            name: "Widget".into(),
            kind: "class".into(),
            global: true,
            functions: vec!["Get".into()],
            methods: vec!["Spawn".into()],
            properties: vec!["Name".into()],
            hooks: vec![("OnMoved".into(), false)],
            ..ClassRecord::default()
        },
        ClassRecord {
            name: "Vector9".into(),
            kind: "value".into(),
            global: true,
            call: true,
            properties: vec!["x".into()],
            ..ClassRecord::default()
        },
    ]
}

fn check(text: &str, server: Vec<ClassRecord>) -> (super::Built, Vec<String>) {
    let records = BTreeMap::from([("server", server), ("ingame", Vec::new())]);
    let mut problems = Problems::default();
    let built = assemble(&records, &files(text), &mut problems);
    (built, problems.list().to_vec())
}

#[test]
fn a_described_class_matches_its_record() {
    let (built, problems) = check(DOC, record());
    assert!(problems.is_empty(), "{problems:#?}");
    let widget = &built.classes[1];
    assert_eq!(widget.id, "ref:class/Widget");
    assert!(widget.global);
    assert_eq!(widget.functions[0].id, "ref:function/Widget.Get");
    assert_eq!(widget.methods[0].id, "ref:method/Widget:Spawn");
    assert_eq!(widget.properties[0].id, "ref:property/Widget.Name");
    assert_eq!(widget.hooks[0].id, "ref:hook/Widget.OnMoved");
    assert_eq!(
        built.classes[0].call.as_ref().unwrap().id,
        "ref:class/Vector9"
    );
    assert_eq!(built.shapes[0].id, "ref:shape/SpawnOptions");
    assert_eq!(built.reasons[0].id, "ref:reason/gone");
}

#[test]
fn the_record_and_the_reference_must_agree() {
    let mut runtime = record();
    runtime[0].methods.push("Despawn".into());
    runtime[0].hooks[0].1 = true;
    runtime[1].call = false;
    runtime.push(ClassRecord {
        name: "Stray".into(),
        kind: "group".into(),
        ..ClassRecord::default()
    });
    let (_, problems) = check(DOC, runtime);
    let text = problems.join("\n");
    assert!(text.contains("the method `Widget.Despawn`"), "{text}");
    assert!(
        text.contains("hook `Widget.OnMoved` says asks = false"),
        "{text}"
    );
    assert!(text.contains("calling `Vector9` is described"), "{text}");
    assert!(text.contains("class `Stray`, which no [[class]]"), "{text}");

    let (_, problems) = check(DOC, Vec::new());
    assert_eq!(problems.len(), 2, "{problems:#?}");
    assert!(problems[0].contains("server scripts do not have it"));
}

#[test]
fn editors_learn_objects_globals_and_hooks() {
    let (built, _) = check(DOC, record());
    let mut out = String::new();
    for class in &built.classes {
        crate::luals::new_class(&mut out, class, "server");
    }
    for line in [
        "---@class Widget\n---@field Name string Its name.\nlocal Widget_methods = {}",
        "---@param options? SpawnOptions\n---@return boolean\n---@return reason?\nfunction Widget_methods:Spawn(options) end",
        "---@class romevi.class.Widget\nWidget = {}",
        "---@return Widget?\nfunction Widget.Get(id) end",
        "---@param fn fun(widget: Widget) The handler.\n---@return Handler # Remove it with `handler:Remove()`.\nfunction Widget.OnMoved(fn) end",
        "---@operator add(Vector9): Vector9",
        "---@overload fun(x: number): Vector9\nVector9 = {}",
    ] {
        assert!(out.contains(line), "missing\n{line}\nin\n{out}");
    }
}

#[test]
fn names_and_types_are_checked() {
    let bad = r#"
[[class]]
name = "HTTPThing"
kind = "class"
summary = "Bad."

[[class.property]]
name = "GetName"
type = "Strin"
summary = "Bad."

[[class.method]]
name = "IsReady"
summary = "Not a boolean."
returns = [{ type = "string" }]
reasons = ["nope"]

[[class.method]]
name = "isready"
summary = "Differs by case."

[[class.hook]]
name = "Moved"
summary = "No On, no asks."
"#;
    let (_, problems) = check(bad, Vec::new());
    let text = problems.join("\n");
    for expected in [
        "class `HTTPThing` is not PascalCase",
        "property `HTTPThing.GetName` starts with Get",
        "names `Strin`",
        "`HTTPThing.IsReady` starts with Is or Has",
        "reason `nope`",
        "`HTTPThing.isready` is not PascalCase",
        "differ only by case",
        "hook `HTTPThing.Moved` is not On",
        "does not say whether it asks",
    ] {
        assert!(text.contains(expected), "missing {expected}:\n{text}");
    }
}

#[test]
fn types_are_read_as_luals_writes_them() {
    assert_eq!(type_names("Player?").unwrap(), ["Player"]);
    assert_eq!(type_names("Player[]|nil").unwrap(), ["Player", "nil"]);
    assert_eq!(
        type_names("'pending'|'resolved'").unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(
        type_names("fun(player: Player, hit?: PlayerHit, ...: any): boolean?").unwrap(),
        ["Player", "PlayerHit", "any", "boolean"]
    );
    assert_eq!(
        type_names("table<string, Player>").unwrap(),
        ["string", "Player"]
    );
    assert_eq!(type_names("fun()").unwrap(), Vec::<String>::new());
    assert!(type_names("Player)").is_err());
    assert!(type_names("fun(").is_err());
}
