// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The reference's classes, shapes, reasons, globals and page members, put together from the
//! doc files.

use super::*;
use crate::{
    build::Problems,
    docs::{self, Loaded},
    model,
};
use romevi_script::reference::ClassRecord;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn assemble(
    records: &BTreeMap<&'static str, Vec<ClassRecord>>,
    files: &[Loaded],
    problems: &mut Problems,
) -> Built {
    let mut classes = read_classes(files, problems);
    let mut shapes = Vec::new();
    let mut reasons = Vec::new();
    let mut globals = Vec::new();
    let mut page = Vec::new();
    for file in files {
        for doc in &file.doc.shape {
            shapes.push(read_shape(file, doc, problems));
        }
        for doc in &file.doc.reason {
            reasons.push(read_reason(file, doc, problems));
        }
        for doc in &file.doc.global {
            globals.push(read_global(file, doc));
        }
        for doc in &file.doc.page {
            page.push(read_page_member(file, doc, problems));
        }
    }
    check_built(records, &classes, &shapes, &reasons, problems);
    classes.sort_by(|a, b| a.id.cmp(&b.id));
    shapes.sort_by(|a, b| a.id.cmp(&b.id));
    reasons.sort_by(|a, b| a.id.cmp(&b.id));
    globals.sort_by(|a, b| a.id.cmp(&b.id));
    page.sort_by(|a, b| a.id.cmp(&b.id));
    Built {
        classes,
        shapes,
        reasons,
        globals,
        page,
    }
}

/// The classes the files describe (`[[class]]`), with the members `[[extend]]` adds.
fn read_classes(files: &[Loaded], problems: &mut Problems) -> Vec<model::Class> {
    let mut classes: Vec<model::Class> = Vec::new();
    for file in files {
        for doc in &file.doc.class {
            if classes.iter().any(|c| c.name == doc.name) {
                problems.add(format!(
                    "{}: class `{}` is described twice",
                    file.path, doc.name
                ));
                continue;
            }
            classes.push(read_class(file, doc, problems));
        }
    }
    for file in files {
        for extend in &file.doc.extend {
            match classes.iter_mut().find(|c| c.name == extend.class) {
                Some(class) => add_members(
                    class,
                    (
                        &extend.property,
                        &extend.function,
                        &extend.method,
                        &extend.hook,
                    ),
                    &file.path,
                    problems,
                ),
                None => problems.add(format!(
                    "{}: [[extend]] names class `{}`, which no [[class]] describes",
                    file.path, extend.class
                )),
            }
        }
    }
    for class in &mut classes {
        class.global = class.call.is_some()
            || !class.functions.is_empty()
            || !class.hooks.is_empty()
            || (class.kind == "group" && !class.properties.is_empty());
    }
    classes
}

/// One `[[class]]`, checked, with its members.
fn read_class(file: &Loaded, doc: &docs::Class, problems: &mut Problems) -> model::Class {
    if !["class", "group", "value"].contains(&doc.kind.as_str()) {
        problems.add(format!(
            "{}: `{}` has kind `{}`; it is class, group or value",
            file.path, doc.name, doc.kind
        ));
    }
    if doc.sides.is_empty() || doc.sides.iter().any(|s| !SIDES.contains(&s.as_str())) {
        problems.add(format!(
            "{}: `{}` has sides {:?}; they are server, ingame",
            file.path, doc.name, doc.sides
        ));
    }
    if !pascal(&doc.name) {
        problems.add(format!(
            "{}: class `{}` is not PascalCase (abbreviations are words: Http, Json)",
            file.path, doc.name
        ));
    }
    if doc.summary.trim().is_empty() {
        problems.add(format!("{}: `{}` has no summary", file.path, doc.name));
    }
    let mut class = model::Class {
        id: format!("ref:class/{}", doc.name),
        name: doc.name.clone(),
        kind: doc.kind.clone(),
        sides: SIDES
            .iter()
            .filter(|s| doc.sides.iter().any(|d| d == *s))
            .map(|s| (*s).to_owned())
            .collect(),
        extends: doc.extends.clone(),
        global: false,
        summary: doc.summary.trim().to_owned(),
        description: doc.description.trim().to_owned(),
        call: None,
        operators: doc.operators.clone(),
        properties: Vec::new(),
        functions: Vec::new(),
        methods: Vec::new(),
        hooks: Vec::new(),
        since: doc.since.clone(),
        see: doc.see.clone(),
        examples: Vec::new(),
        defined_in: file.path.clone(),
    };
    if let Some(call) = &doc.call {
        class.call = Some(member(&class, call, "class", ' ', &file.path));
        if let Some(call) = &mut class.call {
            call.id = class.id.clone();
            call.name = class.name.clone();
        }
    }
    add_members(
        &mut class,
        (&doc.property, &doc.function, &doc.method, &doc.hook),
        &file.path,
        problems,
    );
    class
}

/// One `[[shape]]`, checked.
fn read_shape(file: &Loaded, doc: &docs::Shape, problems: &mut Problems) -> model::Shape {
    if !pascal(&doc.name) {
        problems.add(format!(
            "{}: shape `{}` is not PascalCase",
            file.path, doc.name
        ));
    }
    for field in &doc.fields {
        if !camel(&field.name) {
            problems.add(format!(
                "{}: field `{}` of shape `{}` is not camelCase",
                file.path, field.name, doc.name
            ));
        }
    }
    model::Shape {
        id: format!("ref:shape/{}", doc.name),
        name: doc.name.clone(),
        summary: doc.summary.trim().to_owned(),
        description: doc.description.trim().to_owned(),
        fields: doc.fields.clone(),
        since: doc.since.clone(),
        see: doc.see.clone(),
        defined_in: file.path.clone(),
    }
}

/// One `[[reason]]`, checked.
fn read_reason(file: &Loaded, doc: &docs::Reason, problems: &mut Problems) -> model::Reason {
    let word_ok = !doc.name.is_empty()
        && doc
            .name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'-');
    if !word_ok {
        problems.add(format!(
            "{}: reason `{}` is not lower case words joined by `-`",
            file.path, doc.name
        ));
    }
    model::Reason {
        id: format!("ref:reason/{}", doc.name),
        name: doc.name.clone(),
        summary: doc.summary.trim().to_owned(),
        defined_in: file.path.clone(),
    }
}

/// One Lua global (`[[global]]`).
fn read_global(file: &Loaded, doc: &docs::Global) -> model::Global {
    model::Global {
        id: format!("ref:global/{}", doc.name),
        name: doc.name.clone(),
        sides: doc.sides.clone(),
        summary: doc.summary.trim().to_owned(),
        description: doc.description.trim().to_owned(),
        params: doc.params.clone(),
        returns: doc.returns.clone(),
        since: doc.since.clone(),
        see: doc.see.clone(),
        examples: Vec::new(),
        defined_in: file.path.clone(),
    }
}

/// One member of a page's own API (`[[page]]`), checked.
fn read_page_member(
    file: &Loaded,
    doc: &docs::PageMember,
    problems: &mut Problems,
) -> model::PageMember {
    if !["function", "property"].contains(&doc.kind.as_str()) {
        problems.add(format!(
            "{}: page member `{}` has kind `{}`; it is function or property",
            file.path, doc.name, doc.kind
        ));
    }
    model::PageMember {
        id: format!("ref:page/{}", doc.name),
        name: doc.name.clone(),
        kind: doc.kind.clone(),
        value_type: doc.value_type.clone(),
        summary: doc.summary.trim().to_owned(),
        description: doc.description.trim().to_owned(),
        params: doc.params.clone(),
        since: doc.since.clone(),
        see: doc.see.clone(),
        examples: Vec::new(),
        defined_in: file.path.clone(),
    }
}

/// What is checked once everything is read: types, summaries, names used twice, and the
/// runtime's record of each side.
fn check_built(
    records: &BTreeMap<&'static str, Vec<ClassRecord>>,
    classes: &[model::Class],
    shapes: &[model::Shape],
    reasons: &[model::Reason],
    problems: &mut Problems,
) {
    // Names every type may use.
    let mut known: BTreeSet<String> = BASIC.iter().map(|s| (*s).to_owned()).collect();
    known.extend(classes.iter().map(|c| c.name.clone()));
    known.extend(shapes.iter().map(|s| s.name.clone()));
    let words: BTreeSet<&str> = reasons.iter().map(|r| r.name.as_str()).collect();
    check_classes(classes, &known, &words, problems);
    for shape in shapes {
        if shape.summary.is_empty() {
            problems.add(format!(
                "{}: shape `{}` has no summary",
                shape.defined_in, shape.name
            ));
        }
        for field in &shape.fields {
            check_type(&field.kind, &known, problems, || {
                format!(
                    "{}: field `{}` of `{}`",
                    shape.defined_in, field.name, shape.name
                )
            });
        }
    }
    for reason in reasons {
        if reason.summary.is_empty() {
            problems.add(format!(
                "{}: reason `{}` has no summary",
                reason.defined_in, reason.name
            ));
        }
    }
    for shape in shapes {
        if classes.iter().any(|c| c.name == shape.name) {
            problems.add(format!(
                "`{}` is the name of a class and a shape",
                shape.name
            ));
        }
    }
    for side in SIDES {
        let empty = Vec::new();
        check_record(side, records.get(side).unwrap_or(&empty), classes, problems);
    }
}
