// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Rules 1 to 3 on what was put together: names, types, summaries, and the runtime's record of
//! each side.

use super::*;
use crate::{
    build::Problems,
    docs::{Param, Return},
    model,
};
use romevi_script::reference::ClassRecord;
use std::collections::BTreeSet;

/// The operators LuaLS knows (`---@operator`).
const OPERATORS: [&str; 9] = [
    "add", "sub", "mul", "div", "unm", "mod", "pow", "concat", "len",
];

pub(super) fn check_classes(
    classes: &[model::Class],
    known: &BTreeSet<String>,
    reasons: &BTreeSet<&str>,
    problems: &mut Problems,
) {
    for class in classes {
        check_kind(class, classes, problems);
        check_operators(class, known, problems);
        check_properties(class, known, problems);
        check_members(class, known, reasons, problems);
        check_hooks(class, known, problems);
    }
}

/// The class it extends is described and of its kind; a group has no methods and no call.
fn check_kind(class: &model::Class, classes: &[model::Class], problems: &mut Problems) {
    if let Some(parent) = &class.extends {
        match classes.iter().find(|c| &c.name == parent) {
            None => problems.add(format!(
                "{}: `{}` extends `{parent}`, which no [[class]] describes",
                class.defined_in, class.name
            )),
            Some(found) if found.kind != class.kind => problems.add(format!(
                "{}: `{}` ({}) extends `{parent}` ({}): both must be of one kind",
                class.defined_in, class.name, class.kind, found.kind
            )),
            Some(_) => {}
        }
    }
    if class.kind == "group" && (!class.methods.is_empty() || class.call.is_some()) {
        problems.add(format!(
            "{}: group `{}` has methods or a call: a group has no objects",
            class.defined_in, class.name
        ));
    }
}

fn check_operators(class: &model::Class, known: &BTreeSet<String>, problems: &mut Problems) {
    for operator in &class.operators {
        if !OPERATORS.contains(&operator.op.as_str()) {
            problems.add(format!(
                "{}: `{}` has operator `{}`",
                class.defined_in, class.name, operator.op
            ));
        }
        for kind in operator
            .with
            .iter()
            .chain(std::iter::once(&operator.returns))
        {
            check_type(kind, known, problems, || {
                format!(
                    "{}: operator {} of `{}`",
                    class.defined_in, operator.op, class.name
                )
            });
        }
    }
}

fn check_properties(class: &model::Class, known: &BTreeSet<String>, problems: &mut Problems) {
    let lower_ok = class.kind == "value";
    for property in &class.properties {
        let named = pascal(&property.name) || (lower_ok && camel(&property.name));
        if !named {
            problems.add(format!(
                "{}: property `{}.{}` is not PascalCase",
                property.defined_in, class.name, property.name
            ));
        }
        if property.name.starts_with("Get") {
            problems.add(format!(
                "{}: property `{}.{}` starts with Get: a property is read without a call",
                property.defined_in, class.name, property.name
            ));
        }
        if property.summary.is_empty() {
            problems.add(format!(
                "{}: `{}.{}` has no summary",
                property.defined_in, class.name, property.name
            ));
        }
        check_type(&property.kind, known, problems, || {
            format!(
                "{}: property `{}.{}`",
                property.defined_in, class.name, property.name
            )
        });
    }
}

/// Functions, methods and the call.
fn check_members(
    class: &model::Class,
    known: &BTreeSet<String>,
    reasons: &BTreeSet<&str>,
    problems: &mut Problems,
) {
    let members = class
        .functions
        .iter()
        .chain(&class.methods)
        .chain(class.call.iter());
    for member in members {
        let shown = format!("{}.{}", class.name, member.name);
        if member.name != class.name && !pascal(&member.name) {
            problems.add(format!(
                "{}: `{shown}` is not PascalCase (abbreviations are words: Http, Json)",
                member.defined_in
            ));
        }
        if member.summary.is_empty() {
            problems.add(format!("{}: `{shown}` has no summary", member.defined_in));
        }
        let asks = ["Is", "Has"]
            .into_iter()
            .find(|ask| member.name.starts_with(ask));
        let second = asks.and_then(|ask| member.name.chars().nth(ask.len()));
        if second.is_some_and(|c| c.is_ascii_uppercase())
            && !(member.returns.len() == 1 && member.returns[0].kind == "boolean")
        {
            problems.add(format!(
                "{}: `{shown}` starts with Is or Has, so it returns one boolean",
                member.defined_in
            ));
        }
        check_signature(
            &member.params,
            &member.returns,
            known,
            problems,
            &shown,
            &member.defined_in,
        );
        for word in &member.reasons {
            if !reasons.contains(word.as_str()) {
                problems.add(format!(
                    "{}: `{shown}` gives reason `{word}`, which no [[reason]] describes",
                    member.defined_in
                ));
            }
        }
    }
}

fn check_hooks(class: &model::Class, known: &BTreeSet<String>, problems: &mut Problems) {
    for hook in &class.hooks {
        let shown = format!("{}.{}", class.name, hook.name);
        if !hook.name.starts_with("On") || !pascal(&hook.name) {
            problems.add(format!(
                "{}: hook `{shown}` is not On followed by PascalCase",
                hook.defined_in
            ));
        }
        if hook.summary.is_empty() {
            problems.add(format!("{}: `{shown}` has no summary", hook.defined_in));
        }
        check_signature(&hook.params, &[], known, problems, &shown, &hook.defined_in);
        check_signature(&hook.args, &[], known, problems, &shown, &hook.defined_in);
    }
}

pub(super) fn check_signature(
    params: &[Param],
    returns: &[Return],
    known: &BTreeSet<String>,
    problems: &mut Problems,
    shown: &str,
    path: &str,
) {
    for param in params {
        if param.name.trim().is_empty() || param.kind.trim().is_empty() {
            problems.add(format!(
                "{path}: a parameter of `{shown}` has no name or type"
            ));
            continue;
        }
        check_type(&param.kind, known, problems, || {
            format!("{path}: parameter `{}` of `{shown}`", param.name)
        });
    }
    for value in returns {
        if value.kind.trim().is_empty() {
            problems.add(format!("{path}: a result of `{shown}` has no type"));
            continue;
        }
        check_type(&value.kind, known, problems, || {
            format!("{path}: a result of `{shown}`")
        });
    }
}

pub(super) fn check_type(
    text: &str,
    known: &BTreeSet<String>,
    problems: &mut Problems,
    place: impl Fn() -> String,
) {
    match type_names(text) {
        Err(why) => problems.add(format!("{}: type `{text}` does not read: {why}", place())),
        Ok(names) => {
            for name in names {
                // natives.lua declares the natives' own types (4.7).
                if !known.contains(&name) && !name.starts_with("romevi.native.") {
                    problems.add(format!(
                        "{}: type `{text}` names `{name}`, which is no basic type, class or shape",
                        place()
                    ));
                }
            }
        }
    }
}

/// Rule 1 for one side: the runtime's record and the reference's classes on `side` agree.
pub(super) fn check_record(
    side: &str,
    record: &[ClassRecord],
    classes: &[model::Class],
    problems: &mut Problems,
) {
    for found in record {
        let Some(class) = classes
            .iter()
            .find(|c| c.name == found.name && on_side(&c.sides, side))
        else {
            problems.add(format!(
                "{side} scripts have class `{}`, which no [[class]] with side \"{side}\" \
                 describes: add one beside the Lua file that declares it",
                found.name
            ));
            continue;
        };
        check_recorded_shape(class, found, problems);
        check_recorded_members(side, class, found, problems);
        check_recorded_asks(class, found, problems);
    }
    for class in classes.iter().filter(|c| on_side(&c.sides, side)) {
        if !record.iter().any(|r| r.name == class.name) {
            problems.add(format!(
                "{}: class `{}` is described for {side}, but {side} scripts do not have it",
                class.defined_in, class.name
            ));
        }
    }
}

/// Whether `sides` has `side`.
fn on_side(sides: &[String], side: &str) -> bool {
    sides.iter().any(|s| s == side)
}

/// The class's kind, parent, global and call are the runtime's.
fn check_recorded_shape(class: &model::Class, found: &ClassRecord, problems: &mut Problems) {
    let at = &class.defined_in;
    if class.kind != found.kind {
        problems.add(format!(
            "{at}: `{}` is described as a {}, but the runtime declares a {}",
            class.name, class.kind, found.kind
        ));
    }
    if class.extends != found.extends {
        problems.add(format!(
            "{at}: `{}` is described as extending {:?}, but the runtime's extends {:?}",
            class.name, class.extends, found.extends
        ));
    }
    if class.global != found.global {
        problems.add(format!(
            "{at}: `{}` is {} global in the reference and {} in the runtime",
            class.name,
            if class.global { "a" } else { "no" },
            if found.global { "is one" } else { "is not" }
        ));
    }
    if class.call.is_some() != found.call {
        problems.add(format!(
            "{at}: calling `{}` is {}described, but the runtime {} it",
            class.name,
            if class.call.is_some() { "" } else { "not " },
            if found.call {
                "allows"
            } else {
                "does not allow"
            }
        ));
    }
}

/// The class's functions, methods, properties and hooks on `side` are the runtime's.
fn check_recorded_members(
    side: &str,
    class: &model::Class,
    found: &ClassRecord,
    problems: &mut Problems,
) {
    let at = &class.defined_in;
    let names = |list: Vec<(&String, &Vec<String>)>| -> BTreeSet<String> {
        list.into_iter()
            .filter(|(_, sides)| on_side(sides, side))
            .map(|(name, _)| name.clone())
            .collect()
    };
    let kinds: [(&str, BTreeSet<String>, BTreeSet<String>); 4] = [
        (
            "function",
            names(
                class
                    .functions
                    .iter()
                    .map(|m| (&m.name, &m.sides))
                    .collect(),
            ),
            found.functions.iter().cloned().collect(),
        ),
        (
            "method",
            names(class.methods.iter().map(|m| (&m.name, &m.sides)).collect()),
            found.methods.iter().cloned().collect(),
        ),
        (
            "property",
            names(
                class
                    .properties
                    .iter()
                    .map(|m| (&m.name, &m.sides))
                    .collect(),
            ),
            found.properties.iter().cloned().collect(),
        ),
        (
            "hook",
            names(class.hooks.iter().map(|m| (&m.name, &m.sides)).collect()),
            found.hooks.iter().map(|(name, _)| name.clone()).collect(),
        ),
    ];
    for (kind, described, made) in kinds {
        for name in made.difference(&described) {
            problems.add(format!(
                "{side} scripts have the {kind} `{}.{name}`, which the reference does not \
                 describe: add a [[class.{kind}]] (or [[extend]]) beside its code",
                class.name
            ));
        }
        for name in described.difference(&made) {
            problems.add(format!(
                "{at}: the {kind} `{}.{name}` is described for {side}, but the runtime does \
                 not declare it",
                class.name
            ));
        }
    }
}

/// Each hook says whether it asks as the runtime does.
fn check_recorded_asks(class: &model::Class, found: &ClassRecord, problems: &mut Problems) {
    for (name, asks) in &found.hooks {
        if let Some(hook) = class.hooks.iter().find(|h| &h.name == name)
            && hook.asks != *asks
        {
            problems.add(format!(
                "{}: hook `{}.{name}` says asks = {}, but the runtime's {}",
                hook.defined_in,
                class.name,
                hook.asks,
                if *asks { "asks" } else { "does not ask" }
            ));
        }
    }
}
