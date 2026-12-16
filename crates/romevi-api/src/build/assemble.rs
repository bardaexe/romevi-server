// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The reference put together, and the script surface checked against it.

use super::*;
use crate::{
    docs::{self, Example, Loaded},
    facts::Facts,
    model::{self, Api},
};
use romevi_server::reference;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn assemble(
    facts: &Facts,
    files: &[Loaded],
    example_files: &[docs::LoadedExamples],
    mut natives: model::Natives,
) -> anyhow::Result<Api> {
    let mut problems = Problems::default();
    let crate::classes::Built {
        mut classes,
        shapes,
        reasons,
        mut globals,
        mut page,
    } = crate::classes::assemble(&facts.records, files, &mut problems);
    surface(facts, &globals, &mut problems);
    let events = events(facts, files, &mut problems);
    let commands = commands(facts, files, &mut problems);
    let (settings, convars) = settings(facts, files, &mut problems);
    let manifest = manifest(facts, files, &mut problems);
    let (aces, principals) = permissions(facts, files, &mut problems);

    // Examples kept apart from the entries, by id; one still to be written is not shown. Every
    // id must be an entry's; what an example says is checked in `example_check/`.
    let mut by_id: BTreeMap<String, Vec<Example>> = BTreeMap::new();
    let mut known: BTreeMap<String, &str> = BTreeMap::new();
    for file in example_files {
        for (id, example) in &file.examples {
            known.entry(id.clone()).or_insert(&file.path);
            if !example.todo {
                by_id.entry(id.clone()).or_default().push(example.clone());
            }
        }
    }
    let mut take = |id: &str, into: &mut Vec<Example>| {
        known.remove(id);
        if let Some(more) = by_id.remove(id) {
            into.extend(more);
        }
    };
    for class in &mut classes {
        take(&class.id, &mut class.examples);
        for member in class.functions.iter_mut().chain(&mut class.methods) {
            take(&member.id, &mut member.examples);
        }
        for property in &mut class.properties {
            take(&property.id, &mut property.examples);
        }
        for hook in &mut class.hooks {
            take(&hook.id, &mut hook.examples);
        }
    }
    for global in &mut globals {
        take(&global.id, &mut global.examples);
    }
    for member in &mut page {
        take(&member.id, &mut member.examples);
    }
    for native in &mut natives.entries {
        take(&native.id, &mut native.examples);
    }
    for (id, file) in known {
        if id.starts_with("ref:native/") {
            problems.add(format!(
                "{file}: examples for `{id}`: no native has that name"
            ));
        } else {
            problems.add(format!(
                "{file}: `{id}` is not the id of a class, a member, a Lua global, a page member \
                 or a native"
            ));
        }
    }

    // Every `see` names an id that exists.
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    for class in &classes {
        ids.insert(&class.id);
        ids.extend(class.functions.iter().map(|x| x.id.as_str()));
        ids.extend(class.methods.iter().map(|x| x.id.as_str()));
        ids.extend(class.properties.iter().map(|x| x.id.as_str()));
        ids.extend(class.hooks.iter().map(|x| x.id.as_str()));
    }
    ids.extend(shapes.iter().map(|x| x.id.as_str()));
    ids.extend(reasons.iter().map(|x| x.id.as_str()));
    ids.extend(globals.iter().map(|x| x.id.as_str()));
    ids.extend(page.iter().map(|x| x.id.as_str()));
    ids.extend(events.iter().map(|x| x.id.as_str()));
    ids.extend(commands.iter().map(|x| x.id.as_str()));
    ids.extend(settings.iter().map(|x| x.id.as_str()));
    ids.extend(convars.iter().map(|x| x.id.as_str()));
    ids.extend(manifest.iter().map(|x| x.id.as_str()));
    ids.extend(aces.iter().map(|x| x.id.as_str()));
    ids.extend(principals.iter().map(|x| x.id.as_str()));
    ids.extend(natives.entries.iter().map(|x| x.id.as_str()));
    let mut sees: Vec<(&String, &Vec<String>)> = events
        .iter()
        .map(|x| (&x.id, &x.see))
        .chain(commands.iter().map(|x| (&x.id, &x.see)))
        .chain(settings.iter().map(|x| (&x.id, &x.see)))
        .chain(manifest.iter().map(|x| (&x.id, &x.see)))
        .chain(shapes.iter().map(|x| (&x.id, &x.see)))
        .chain(globals.iter().map(|x| (&x.id, &x.see)))
        .chain(page.iter().map(|x| (&x.id, &x.see)))
        .collect();
    for class in &classes {
        sees.push((&class.id, &class.see));
        for member in class
            .functions
            .iter()
            .chain(&class.methods)
            .chain(&class.call)
        {
            sees.push((&member.id, &member.see));
        }
        sees.extend(class.properties.iter().map(|x| (&x.id, &x.see)));
        sees.extend(class.hooks.iter().map(|x| (&x.id, &x.see)));
    }
    for (id, see) in sees {
        for target in see {
            if !ids.contains(target.as_str()) {
                problems.add(format!("`{id}` refers to `{target}`, which is no id"));
            }
        }
    }
    if !problems.0.is_empty() {
        anyhow::bail!(
            "the API reference and the code disagree ({} problems):\n- {}",
            problems.0.len(),
            problems.0.join("\n- ")
        );
    }
    let members = classes
        .iter()
        .map(|c| c.functions.len() + c.methods.len() + c.properties.len() + c.hooks.len())
        .sum();
    let counts = BTreeMap::from([
        ("classes", classes.len()),
        ("members", members),
        ("shapes", shapes.len()),
        ("reasons", reasons.len()),
        ("globals", globals.len()),
        ("page", page.len()),
        ("events", events.len()),
        ("commands", commands.len()),
        ("settings", settings.len()),
        ("convars", convars.len()),
        ("manifest", manifest.len()),
        ("aces", aces.len()),
        ("principals", principals.len()),
        ("natives", natives.entries.len()),
    ]);
    Ok(Api {
        schema_version: model::SCHEMA_VERSION,
        generated_by: "cargo run -p romevi-api",
        protocol: reference::PROTOCOL.to_owned(),
        game_build: facts.game_build.clone(),
        id_kinds: id_kinds(),
        counts,
        classes,
        shapes,
        reasons,
        globals,
        page,
        events,
        commands,
        settings,
        convars,
        manifest,
        aces,
        principals,
        natives,
    })
}

/// Rule 1 of the reference, for the globals: on each side, scripts have the classes and groups
/// the runtime recorded (checked against `[[class]]` in `classes.rs`), the `[[global]]` names,
/// and Lua's own that the sandbox keeps. Any other global is a problem.
pub(super) fn surface(facts: &Facts, globals: &[model::Global], problems: &mut Problems) {
    for side in SIDES {
        let (surface, baseline) = facts.side(side);
        let recorded: BTreeSet<&str> = facts
            .records
            .get(side)
            .into_iter()
            .flatten()
            .map(|record| record.name.as_str())
            .collect();
        for global in surface {
            let root = global.name.split(['.', ':']).next().unwrap_or_default();
            let described = globals
                .iter()
                .any(|g| g.name == global.name && g.sides.iter().any(|s| s == side));
            if internal(&global.name)
                || recorded.contains(root)
                || described
                || baseline.iter().any(|b| b.name == global.name)
            {
                continue;
            }
            problems.add(format!(
                "{side} scripts have `{}` ({}), which is not part of the API: scripts have only \
                 its classes and groups, the [[global]] names and Lua's own",
                global.name, global.kind
            ));
        }
        for global in globals.iter().filter(|g| g.sides.iter().any(|s| s == side)) {
            if !surface.iter().any(|g| g.name == global.name) {
                problems.add(format!(
                    "{}: [[global]] `{}` is described for {side}, but {side} scripts do not \
                     have it",
                    global.defined_in, global.name
                ));
            }
        }
    }
    for global in globals {
        if global.sides.is_empty() || global.sides.iter().any(|s| !SIDES.contains(&s.as_str())) {
            problems.add(format!(
                "{}: [[global]] `{}` has sides {:?}; they are server and ingame",
                global.defined_in, global.name, global.sides
            ));
        }
    }
}
