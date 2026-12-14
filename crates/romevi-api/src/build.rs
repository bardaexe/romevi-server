//! The reference, put together from the code's facts and the doc files, and every way the two
//! disagree. A disagreement is never papered over: `build` fails, listing each one with the file
//! to change.
use crate::{
    docs::{self, Example, Loaded, Param},
    facts::Facts,
    model::{self, Api},
};
use romevi_script::CommandSpec;
use romevi_server::surface::{self as server, Takes};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const SIDES: [&str; 2] = ["server", "ingame"];

/// The kinds of id, and what each names.
pub fn id_kinds() -> BTreeMap<&'static str, &'static str> {
    BTreeMap::from([
        (
            "class",
            "A class, a group or a value type: ref:class/Player, ref:class/Thread, ref:class/Vector3",
        ),
        (
            "function",
            "A function of a class or a group, called with a dot: ref:function/Player.Get, ref:function/Thread.Wait",
        ),
        (
            "method",
            "A method of a class's objects, called with a colon: ref:method/Promise:Await",
        ),
        (
            "property",
            "A property of an object or of a group, read without a call: ref:property/Resource.Name",
        ),
        ("hook", "A hook of a class: ref:hook/Server.OnTick"),
        (
            "shape",
            "A plain table with named fields: ref:shape/CommandOptions",
        ),
        (
            "reason",
            "A word a method gives with `false`: ref:reason/gone",
        ),
        (
            "global",
            "One of Lua's own names whose behaviour ROME VI defines: ref:global/print",
        ),
        ("page", "A member of a page's `Nui` object: ref:page/call"),
        (
            "event",
            "A message between the server and players' games, or one the server hands the resources' hooks: ref:event/romevi:playerDied",
        ),
        (
            "command",
            "A console command or a server.cfg line: ref:command/sv_maxclients, ref:command/ensure",
        ),
        (
            "setting",
            "A `set <name> <value>` setting of the server's own: ref:setting/population_crowd",
        ),
        (
            "convar",
            "A setting resources read with Server.GetSetting that the server itself uses: ref:convar/hit_rewind_ms",
        ),
        ("manifest", "A manifest.lua key: ref:manifest/ui_page"),
        (
            "ace",
            "An ACE object the server checks: ref:ace/command.kick",
        ),
        (
            "principal",
            "A kind of ACE principal: ref:principal/group.admin",
        ),
        ("native", "A game native: ref:native/SET_ENTITY_HEALTH"),
    ])
}

/// Where problems are collected.
#[derive(Default)]
pub(crate) struct Problems(Vec<String>);

impl Problems {
    pub(crate) fn add(&mut self, text: String) {
        self.0.push(text);
    }

    #[cfg(test)]
    pub(crate) fn list(&self) -> &[String] {
        &self.0
    }
}

fn internal(name: &str) -> bool {
    name.split(['.', ':']).any(|part| part.starts_with("__"))
}

/// Every Lua example must compile.
pub fn check_lua(lua: &romevi_script::mlua::Lua, code: &str) -> Result<(), String> {
    lua.load(code)
        .set_name("=example")
        .into_function()
        .map(drop)
        .map_err(|error| error.to_string())
}

pub fn build(root: &Path) -> anyhow::Result<Api> {
    let facts = Facts::read(root)?;
    let files = docs::load(root)?;
    let examples = docs::load_examples(root)?;
    let natives = crate::natives::read(root)?;
    assemble(&facts, &files, &examples, natives)
}

fn assemble(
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

    // Examples kept apart from the entries, by id.
    let lua = romevi_script::mlua::Lua::new();
    let mut by_id: BTreeMap<String, Vec<Example>> = BTreeMap::new();
    for file in example_files {
        for (id, example) in &file.examples {
            by_id.entry(id.clone()).or_default().push(example.clone());
        }
    }
    let mut take = |id: &str, into: &mut Vec<Example>| {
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
    for id in by_id.keys() {
        let file = example_files
            .iter()
            .find(|f| f.examples.iter().any(|(i, _)| i == id))
            .map_or("", |f| f.path.as_str());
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
    let mut all_examples: Vec<(&String, &Example)> = natives
        .entries
        .iter()
        .flat_map(|n| n.examples.iter().map(move |e| (&n.id, e)))
        .chain(
            globals
                .iter()
                .flat_map(|g| g.examples.iter().map(move |e| (&g.id, e))),
        )
        .chain(
            page.iter()
                .flat_map(|p| p.examples.iter().map(move |e| (&p.id, e))),
        )
        .collect();
    for class in &classes {
        all_examples.extend(class.examples.iter().map(|e| (&class.id, e)));
        for member in class.functions.iter().chain(&class.methods) {
            all_examples.extend(member.examples.iter().map(|e| (&member.id, e)));
        }
        for property in &class.properties {
            all_examples.extend(property.examples.iter().map(|e| (&property.id, e)));
        }
        for hook in &class.hooks {
            all_examples.extend(hook.examples.iter().map(|e| (&hook.id, e)));
        }
    }
    for (id, example) in all_examples {
        if example.title.trim().is_empty() {
            problems.add(format!("an example of `{id}` has no title"));
        }
        if let Err(why) = check_lua(&lua, &example.lua) {
            problems.add(format!(
                "the example \"{}\" of `{id}` is not valid Lua: {why}",
                example.title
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
        protocol: server::PROTOCOL.to_owned(),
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
fn surface(facts: &Facts, globals: &[model::Global], problems: &mut Problems) {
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

fn events(facts: &Facts, files: &[Loaded], problems: &mut Problems) -> Vec<model::Event> {
    let mut list = Vec::new();
    let not_events: BTreeSet<&str> = files
        .iter()
        .flat_map(|f| f.doc.not_event.iter().map(|n| n.name.as_str()))
        .collect();
    for file in files {
        for doc in &file.doc.event {
            if !facts.events.contains(&doc.name) {
                problems.add(format!(
                    "{}: event `{}` is described, but no code raises or hears it",
                    file.path, doc.name
                ));
            }
            if !["resources", "game", "internal"].contains(&doc.audience.as_str()) {
                problems.add(format!(
                    "{}: event `{}` has audience `{}`",
                    file.path, doc.name, doc.audience
                ));
            }
            list.push(model::Event {
                id: format!("ref:event/{}", doc.name),
                name: doc.name.clone(),
                audience: doc.audience.clone(),
                summary: doc.summary.trim().to_owned(),
                description: doc.description.trim().to_owned(),
                source: doc.source.clone(),
                args: doc.args.clone(),
                fields: doc.fields.clone(),
                since: doc.since.clone(),
                see: doc.see.clone(),
                defined_in: file.path.clone(),
            });
        }
        for not in &file.doc.not_event {
            if !facts.events.contains(&not.name) {
                problems.add(format!(
                    "{}: `{}` is listed as not an event, but the code no longer has it",
                    file.path, not.name
                ));
            }
        }
    }
    for name in &facts.events {
        if !list.iter().any(|e| &e.name == name) && !not_events.contains(name.as_str()) {
            problems.add(format!(
                "the code raises or hears `{name}`, which no [[event]] (or [[not_event]]) \
                 describes: add it to crates/romevi-server/src/events.api.toml"
            ));
        }
    }
    let mut seen = BTreeSet::new();
    for event in &list {
        if !seen.insert(&event.name) {
            problems.add(format!("event `{}` is described twice", event.name));
        }
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

fn command_params(spec: &CommandSpec) -> Vec<model::CommandParam> {
    spec.params
        .iter()
        .map(|p| model::CommandParam {
            name: p.name.clone(),
            kind: format!("{:?}", p.kind).to_ascii_lowercase(),
            optional: p.optional,
            choices: p.choices.clone(),
            doc: p.help.clone().unwrap_or_default(),
        })
        .collect()
}

fn directive_params(args: &[Param]) -> Vec<model::CommandParam> {
    args.iter()
        .map(|p| model::CommandParam {
            name: p.name.clone(),
            kind: p.kind.clone(),
            optional: p.optional,
            choices: Vec::new(),
            doc: p.doc.clone(),
        })
        .collect()
}

fn directive_usage(name: &str, args: &[Param]) -> String {
    let mut usage = name.to_owned();
    for arg in args {
        if arg.optional {
            usage.push_str(&format!(" [{}]", arg.name));
        } else {
            usage.push_str(&format!(" <{}>", arg.name));
        }
    }
    usage
}

fn commands(facts: &Facts, files: &[Loaded], problems: &mut Problems) -> Vec<model::Command> {
    let notes: BTreeMap<&str, (&str, &str)> = files
        .iter()
        .flat_map(|f| {
            f.doc
                .command
                .iter()
                .map(move |c| (c.name.as_str(), (c.description.as_str(), f.path.as_str())))
        })
        .collect();
    for name in notes.keys() {
        if !facts.commands.iter().any(|c| c.name == *name) {
            problems.add(format!(
                "a [[command]] note is for `{name}`, which is not a console command"
            ));
        }
    }
    let mut list: Vec<model::Command> = facts
        .commands
        .iter()
        .map(|c| {
            let mut contexts = vec!["console".to_owned()];
            if c.name != "quit" {
                contexts.push("resource".to_owned());
            }
            if facts.player_commands.contains(&c.name) {
                contexts.push("player".to_owned());
            }
            let (description, defined_in) = notes
                .get(c.name)
                .map_or(("", "crates/romevi-server/src/console.rs"), |(d, p)| {
                    (*d, *p)
                });
            model::Command {
                id: format!("ref:command/{}", c.name),
                name: c.name.to_owned(),
                aliases: c.aliases.iter().map(|a| (*a).to_owned()).collect(),
                contexts,
                group: Some(c.group.to_owned()),
                summary: c.spec.help.clone().unwrap_or_default(),
                description: description.trim().to_owned(),
                usage: c.spec.usage(c.name),
                params: command_params(&c.spec),
                options: c
                    .spec
                    .options
                    .iter()
                    .map(|o| model::CommandOption {
                        name: o.name.clone(),
                        value: o.value.clone(),
                        doc: o.help.clone().unwrap_or_default(),
                    })
                    .collect(),
                ace: Some(format!("command.{}", c.name)),
                status: "active".into(),
                default: None,
                live: true,
                console: None,
                example: None,
                see: Vec::new(),
                defined_in: defined_in.to_owned(),
            }
        })
        .collect();
    let mut documented = BTreeSet::new();
    for file in files {
        for doc in &file.doc.directive {
            documented.insert(doc.name.clone());
            if !facts.directives.contains(&doc.name) {
                problems.add(format!(
                    "{}: server.cfg line `{}` is described, but server.cfg does not read it",
                    file.path, doc.name
                ));
            }
            if let Some(console) = &doc.console
                && !facts.commands.iter().any(|c| c.name == console)
            {
                problems.add(format!(
                    "{}: `{}` names console command `{console}`, which does not exist",
                    file.path, doc.name
                ));
            }
            if doc.check {
                let checked = server::check_config_line(&doc.example);
                match (doc.status.as_str(), checked) {
                    ("refused", Ok(())) => problems.add(format!(
                        "{}: `{}` is said to be refused, but server.cfg takes `{}`",
                        file.path, doc.name, doc.example
                    )),
                    ("refused", Err(_)) | (_, Ok(())) => {}
                    (_, Err(why)) => problems.add(format!(
                        "{}: server.cfg refuses the example of `{}` (`{}`): {why:#}",
                        file.path, doc.name, doc.example
                    )),
                }
            }
            let restart = facts.start_only.contains(&doc.name.as_str())
                || facts.restart.contains(&doc.name.as_str());
            let merged = list.iter_mut().find(|c| c.name == doc.name);
            match merged {
                Some(command) => {
                    command.contexts.insert(0, "server.cfg".into());
                    command.summary = doc.summary.trim().to_owned();
                    command.description = [doc.description.trim(), command.description.as_str()]
                        .iter()
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("\n\n");
                    command.default = doc.default.clone().or_else(|| directive_default(&doc.name));
                    command.example = Some(doc.example.clone());
                    command.see = doc.see.clone();
                    command.defined_in = file.path.clone();
                }
                None => list.push(model::Command {
                    id: format!("ref:command/{}", doc.name),
                    name: doc.name.clone(),
                    aliases: Vec::new(),
                    contexts: vec!["server.cfg".into()],
                    group: None,
                    summary: doc.summary.trim().to_owned(),
                    description: doc.description.trim().to_owned(),
                    usage: directive_usage(&doc.name, &doc.args),
                    params: directive_params(&doc.args),
                    options: Vec::new(),
                    ace: None,
                    status: doc.status.clone(),
                    default: doc.default.clone().or_else(|| directive_default(&doc.name)),
                    live: !restart && doc.status == "active" && doc.console.is_some(),
                    console: doc.console.clone(),
                    example: Some(doc.example.clone()),
                    see: doc.see.clone(),
                    defined_in: file.path.clone(),
                }),
            }
        }
    }
    for name in &facts.directives {
        if !documented.contains(name) {
            problems.add(format!(
                "server.cfg reads `{name}` lines, which no [[directive]] describes: add it to \
                 crates/romevi-server/src/config.api.toml"
            ));
        }
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

/// The defaults the code holds for server.cfg lines.
fn directive_default(name: &str) -> Option<String> {
    match name {
        "sv_maxclients" => Some(romevi_session::MAX_PLAYERS.to_string()),
        "endpoint_add_tcp" => Some(romevi_session::DEFAULT_ADDRESS.to_owned()),
        _ => None,
    }
}

fn takes_text(takes: Takes) -> (String, String, Option<model::Range>) {
    match takes {
        Takes::Number(min, max, unit) => (
            "number".into(),
            format!("a number from {min} to {max}{unit}"),
            Some(model::Range {
                min,
                max,
                unit: (!unit.is_empty()).then(|| unit.trim().to_owned()),
            }),
        ),
        Takes::Whole(min, max, unit) => (
            "whole".into(),
            format!("a whole number from {min} to {max}{unit}"),
            Some(model::Range {
                min: min as f64,
                max: max as f64,
                unit: (!unit.is_empty()).then(|| unit.trim().to_owned()),
            }),
        ),
        Takes::Switch => (
            "switch".into(),
            "on or off (also 1/0, true/false, yes/no)".into(),
            None,
        ),
    }
}

fn settings(
    facts: &Facts,
    files: &[Loaded],
    problems: &mut Problems,
) -> (Vec<model::Setting>, Vec<model::Convar>) {
    let mut list = Vec::new();
    let mut convars = Vec::new();
    let known =
        |name: &str| facts.settings.contains(name) || facts.world.iter().any(|(w, _)| *w == name);
    for file in files {
        for doc in &file.doc.setting {
            if !known(&doc.name) {
                problems.add(format!(
                    "{}: setting `{}` is described, but `set` does not treat it as the server's \
                     own",
                    file.path, doc.name
                ));
            }
            if let Some(console) = &doc.console
                && !facts.commands.iter().any(|c| c.name == console)
            {
                problems.add(format!(
                    "{}: `{}` names console command `{console}`, which does not exist",
                    file.path, doc.name
                ));
            }
            let line = format!("set {} \"{}\"", doc.name, doc.example);
            match (doc.status.as_str(), server::check_config_line(&line)) {
                ("refused", Ok(())) => problems.add(format!(
                    "{}: `{}` is said to be refused, but server.cfg takes `{line}`",
                    file.path, doc.name
                )),
                ("refused", Err(_)) | (_, Ok(())) => {}
                (_, Err(why)) => problems.add(format!(
                    "{}: server.cfg refuses the example of `{}` (`{line}`): {why:#}",
                    file.path, doc.name
                )),
            }
            let world = facts.world.iter().find(|(w, _)| *w == doc.name);
            let (kind, takes, range, default, live, console) = match world {
                Some((name, takes)) => {
                    if doc.takes.is_some() || doc.default.is_some() {
                        problems.add(format!(
                            "{}: `{name}` takes and defaults come from the code; remove them",
                            file.path
                        ));
                    }
                    let (kind, text, range) = takes_text(*takes);
                    (
                        kind,
                        text,
                        range,
                        server::world_setting_default(name),
                        true,
                        Some("set".to_owned()),
                    )
                }
                None => (
                    "text".to_owned(),
                    doc.takes.clone().unwrap_or_else(|| "text".into()),
                    None,
                    doc.default.clone(),
                    doc.status == "active"
                        && doc.console.is_some()
                        && !facts.restart.contains(&doc.name.as_str()),
                    doc.console.clone(),
                ),
            };
            if let Some((name, _)) = world {
                convars.push(model::Convar {
                    id: format!("ref:convar/{name}"),
                    name: (*name).to_owned(),
                    summary: doc.summary.trim().to_owned(),
                    kind: kind.clone(),
                    default: default.clone(),
                    setting: format!("ref:setting/{name}"),
                });
            }
            list.push(model::Setting {
                id: format!("ref:setting/{}", doc.name),
                name: doc.name.clone(),
                summary: doc.summary.trim().to_owned(),
                description: doc.description.trim().to_owned(),
                kind,
                takes,
                range,
                default,
                live,
                console,
                convar: world.is_some(),
                status: doc.status.clone(),
                example: line,
                see: doc.see.clone(),
                defined_in: file.path.clone(),
            });
        }
    }
    let names = facts
        .settings
        .iter()
        .map(String::as_str)
        .chain(facts.world.iter().map(|(w, _)| *w));
    for name in names {
        if !list.iter().any(|s| s.name == name) {
            problems.add(format!(
                "`set {name}` is one of the server's own settings, which no [[setting]] \
                 describes: add it to crates/romevi-server/src/config.api.toml"
            ));
        }
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    convars.sort_by(|a, b| a.id.cmp(&b.id));
    (list, convars)
}

fn manifest(facts: &Facts, files: &[Loaded], problems: &mut Problems) -> Vec<model::ManifestKey> {
    let mut list = Vec::new();
    let mut covered = BTreeSet::new();
    for file in files {
        for doc in &file.doc.manifest {
            for name in std::iter::once(&doc.name).chain(&doc.aliases) {
                covered.insert(name.clone());
                if !facts.manifest_keys.contains(&name.as_str()) {
                    problems.add(format!(
                        "{}: manifest key `{name}` is described, but manifests do not read it",
                        file.path
                    ));
                }
            }
            list.push(model::ManifestKey {
                id: format!("ref:manifest/{}", doc.name),
                name: doc.name.clone(),
                aliases: doc.aliases.clone(),
                status: "read".into(),
                summary: doc.summary.trim().to_owned(),
                description: doc.description.trim().to_owned(),
                takes: doc.takes.clone(),
                example: Some(doc.example.clone()),
                see: doc.see.clone(),
                defined_in: file.path.clone(),
            });
        }
    }
    for name in &facts.manifest_keys {
        if !covered.contains(*name) {
            problems.add(format!(
                "manifests read `{name}`, which no [[manifest]] describes: add it to \
                 crates/romevi-script/src/manifest.api.toml"
            ));
        }
    }
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

fn permissions(
    facts: &Facts,
    files: &[Loaded],
    problems: &mut Problems,
) -> (Vec<model::Ace>, Vec<model::Principal>) {
    let allowed = |object: &str| {
        facts
            .default_aces
            .iter()
            .filter(|(_, o, allow)| o == object && *allow)
            .map(|(p, _, _)| p.clone())
            .collect::<Vec<_>>()
    };
    let mut aces = vec![model::Ace {
        id: "ref:ace/command".into(),
        object: "command".into(),
        summary: "Every command: covers `command.<name>` for each one, the server's and the \
                  resources'."
            .into(),
        allowed_by_default: allowed("command"),
        command: None,
    }];
    for command in &facts.commands {
        let object = format!("command.{}", command.name);
        aces.push(model::Ace {
            id: format!("ref:ace/{object}"),
            allowed_by_default: allowed(&object),
            object,
            summary: format!(
                "Run the console command `{}` from a resource's `Command.Run`{}.",
                command.name,
                if facts.player_commands.contains(&command.name) {
                    ", or as a player"
                } else {
                    ""
                }
            ),
            command: Some(format!("ref:command/{}", command.name)),
        });
    }
    for (principal, object, _) in &facts.default_aces {
        if !aces.iter().any(|a| &a.object == object) {
            problems.add(format!(
                "every server allows {principal} `{object}`, an object the reference does not list"
            ));
        }
    }
    aces.sort_by(|a, b| a.id.cmp(&b.id));
    let mut principals: Vec<model::Principal> = files
        .iter()
        .flat_map(|file| {
            file.doc.principal.iter().map(|doc| model::Principal {
                id: format!("ref:principal/{}", doc.name),
                name: doc.name.clone(),
                summary: doc.summary.trim().to_owned(),
                defined_in: file.path.clone(),
            })
        })
        .collect();
    for known in [romevi_script::ace::ADMINS, romevi_script::ace::EVERYONE] {
        if !principals.iter().any(|p| p.name == known) {
            problems.add(format!("no [[principal]] describes `{known}`"));
        }
    }
    for principal in &principals {
        let written = principal.name.replace(['<', '>'], "x");
        if let Err(why) = romevi_script::ace::check_principal(&written) {
            problems.add(format!("principal `{}`: {why}", principal.name));
        }
    }
    principals.sort_by(|a, b| a.id.cmp(&b.id));
    (aces, principals)
}

#[cfg(test)]
mod tests {
    #[test]
    fn internal_names_are_left_out() {
        assert!(super::internal("__resourceName"));
        assert!(super::internal("Thread.__x"));
        assert!(!super::internal("Thread.Wait"));
    }
}
