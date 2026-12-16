// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the reference says, by side, and the entries: where each id's example goes.

use crate::{
    build::Reference,
    docs::Param,
    model::{Api, Native},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct ClassView {
    pub(super) extends: Option<String>,
    /// Functions and hooks, with what they take (a hook: what comes before its handler).
    pub(super) functions: BTreeMap<String, Vec<Param>>,
    pub(super) properties: BTreeSet<String>,
}

#[derive(Default)]
pub(super) struct Side {
    pub(super) name: &'static str,
    /// Every global name a script of this side has.
    pub(super) globals: BTreeSet<String>,
    /// For a global table of Lua's library, its fields (`string.format`).
    pub(super) library: BTreeMap<String, BTreeSet<String>>,
    /// The classes and groups scripts find by name.
    pub(super) classes: BTreeMap<String, ClassView>,
    /// Every method, with what it takes, in each class that has it.
    pub(super) methods: BTreeMap<String, Vec<Vec<Param>>>,
    /// Every member's name: properties, functions, hooks and methods.
    pub(super) members: BTreeSet<String>,
}

impl Side {
    pub(super) fn where_(&self) -> &'static str {
        if self.name == "server" {
            "on the server"
        } else {
            "inside an in-game function"
        }
    }

    /// A function, hook or property of a class (or the class it builds on).
    pub(super) fn member(&self, class: &str, name: &str) -> Option<Option<&Vec<Param>>> {
        let mut at = Some(class);
        while let Some(class) = at {
            let view = self.classes.get(class)?;
            if let Some(params) = view.functions.get(name) {
                return Some(Some(params));
            }
            if view.properties.contains(name) {
                return Some(None);
            }
            at = view.extends.as_deref();
        }
        None
    }
}

pub(super) struct Natives<'a> {
    /// Callable natives by domain, then name.
    pub(super) domains: BTreeMap<&'a str, BTreeMap<&'a str, &'a Native>>,
    /// Every native by name, refused ones too.
    pub(super) all: BTreeMap<&'a str, &'a Native>,
    /// Older names, and the native's own.
    pub(super) aliases: BTreeMap<&'a str, &'a Native>,
}

pub(super) struct Index<'a> {
    pub(super) server: Side,
    pub(super) ingame: Side,
    pub(super) natives: Natives<'a>,
}

impl<'a> Index<'a> {
    pub(super) fn new(reference: &'a Reference) -> Self {
        let api = &reference.api;
        let side = |name: &'static str| {
            let (surface, baseline) = reference.facts.side(name);
            let mut side = Side {
                name,
                ..Side::default()
            };
            for global in surface.iter().chain(baseline) {
                let mut parts = global.name.split(['.', ':']);
                let root = parts.next().unwrap_or_default().to_owned();
                if let Some(field) = parts.next() {
                    side.library
                        .entry(root.clone())
                        .or_default()
                        .insert(field.to_owned());
                }
                side.globals.insert(root);
            }
            for global in api.globals.iter().filter(|g| on(&g.sides, name)) {
                side.globals.insert(global.name.clone());
            }
            for class in api.classes.iter().filter(|c| on(&c.sides, name)) {
                let mut view = ClassView {
                    extends: class.extends.clone(),
                    ..ClassView::default()
                };
                for function in class.functions.iter().filter(|f| on(&f.sides, name)) {
                    view.functions
                        .insert(function.name.clone(), function.params.clone());
                    side.members.insert(function.name.clone());
                }
                for hook in class.hooks.iter().filter(|h| on(&h.sides, name)) {
                    view.functions
                        .insert(hook.name.clone(), hook.params.clone());
                    side.members.insert(hook.name.clone());
                }
                for property in class.properties.iter().filter(|p| on(&p.sides, name)) {
                    view.properties.insert(property.name.clone());
                    side.members.insert(property.name.clone());
                }
                for method in class.methods.iter().filter(|m| on(&m.sides, name)) {
                    side.methods
                        .entry(method.name.clone())
                        .or_default()
                        .push(method.params.clone());
                    side.members.insert(method.name.clone());
                }
                if class.global {
                    side.globals.insert(class.name.clone());
                    side.classes.insert(class.name.clone(), view);
                }
            }
            side
        };
        let mut natives = Natives {
            domains: BTreeMap::new(),
            all: BTreeMap::new(),
            aliases: BTreeMap::new(),
        };
        for native in &api.natives.entries {
            natives.all.insert(&native.name, native);
            for alias in &native.aliases {
                natives.aliases.insert(alias, native);
            }
            if native.refused.is_none() {
                natives
                    .domains
                    .entry(&native.domain)
                    .or_default()
                    .insert(&native.name, native);
            }
        }
        Self {
            server: side("server"),
            ingame: side("ingame"),
            natives,
        }
    }
}

pub(super) fn on(sides: &[String], side: &str) -> bool {
    sides.iter().any(|s| s == side)
}

pub(super) struct Entry {
    /// The examples file it goes in; none for a native (the file of its domain).
    pub(super) home: Option<String>,
    /// Whether rule 4 wants an example of it: a class, function, method or hook.
    pub(super) required: bool,
    /// Its reference's words, for the names it gives itself.
    pub(super) text: String,
    /// A native's domain.
    pub(super) domain: Option<String>,
}

/// `crates/x/y.api.toml` -> `crates/x/y.examples.toml`.
pub fn home_of(defined_in: &str) -> String {
    match defined_in.strip_suffix(".api.toml") {
        Some(stem) => format!("{stem}.examples.toml"),
        None => defined_in.to_owned(),
    }
}

pub(super) fn params_text(params: &[Param]) -> String {
    params
        .iter()
        .map(|p| format!("{} {}", p.kind, p.doc))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn entries(api: &Api) -> BTreeMap<String, Entry> {
    let mut entries = BTreeMap::new();
    let mut add = |id: &str, defined_in: &str, required: bool, text: String| {
        entries.insert(
            id.to_owned(),
            Entry {
                home: Some(home_of(defined_in)),
                required,
                text,
                domain: None,
            },
        );
    };
    for class in &api.classes {
        let mut text = format!("{} {}", class.summary, class.description);
        if let Some(call) = &class.call {
            text.push(' ');
            text.push_str(&params_text(&call.params));
        }
        add(&class.id, &class.defined_in, true, text);
        for member in class.functions.iter().chain(&class.methods) {
            let returns: Vec<String> = member
                .returns
                .iter()
                .map(|r| format!("{} {}", r.kind, r.doc))
                .collect();
            add(
                &member.id,
                &member.defined_in,
                true,
                format!(
                    "{} {} {} {}",
                    member.summary,
                    member.description,
                    params_text(&member.params),
                    returns.join(" ")
                ),
            );
        }
        for property in &class.properties {
            add(
                &property.id,
                &property.defined_in,
                false,
                format!(
                    "{} {} {}",
                    property.kind, property.summary, property.description
                ),
            );
        }
        for hook in &class.hooks {
            add(
                &hook.id,
                &hook.defined_in,
                true,
                format!(
                    "{} {} {} {}",
                    hook.summary,
                    hook.description,
                    params_text(&hook.params),
                    params_text(&hook.args)
                ),
            );
        }
    }
    for global in &api.globals {
        add(
            &global.id,
            &global.defined_in,
            false,
            format!(
                "{} {} {}",
                global.summary,
                global.description,
                params_text(&global.params)
            ),
        );
    }
    for member in &api.page {
        add(
            &member.id,
            &member.defined_in,
            false,
            format!(
                "{} {} {}",
                member.summary,
                member.description,
                params_text(&member.params)
            ),
        );
    }
    for native in &api.natives.entries {
        entries.insert(
            native.id.clone(),
            Entry {
                home: None,
                required: false,
                text: String::new(),
                domain: Some(native.domain.clone()),
            },
        );
    }
    entries
}

/// The names a reference's words give: `'quoted'` and `` `code` `` (without its quotes).
pub(super) fn given_names(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for (index, piece) in text.split('`').enumerate() {
        if index % 2 == 1 {
            names.insert(piece.trim_matches(['\'', '"']).to_owned());
        }
    }
    let mut rest = text;
    while let Some(start) = rest.find('\'') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('\'') else { break };
        let word = &after[..end];
        if !word.is_empty() && !word.contains(char::is_whitespace) {
            names.insert(word.to_owned());
        }
        rest = &after[end + 1..];
    }
    names
}
