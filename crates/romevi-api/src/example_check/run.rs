// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Checking one example and every example.

use super::*;
use crate::{
    build::Reference,
    docs::{Example, NATIVE_EXAMPLES},
    model::Api,
};
use std::collections::{BTreeMap, BTreeSet};

/// The non-blank lines an example has (rule 3 of the brief's 10.1): at least, at most, and at
/// most with an in-game function.
const MIN_LINES: usize = 3;
const MAX_LINES: usize = 12;
const MAX_LINES_IN_GAME: usize = 16;

/// The most lines an example has, with an in-game function or without.
const fn most_lines(in_game: bool) -> usize {
    if in_game {
        MAX_LINES_IN_GAME
    } else {
        MAX_LINES
    }
}

/// The problems of one example, without starting it.
pub(super) fn check_one(index: &Index, given: BTreeSet<String>, example: &Example) -> Vec<String> {
    let mut problems = Vec::new();
    if !check_text(example, &mut problems) {
        return problems;
    }
    let (tokens, comments) = lex(&example.lua);
    for (line, comment) in &comments {
        if comment.contains("...") || comment.contains('\u{2026}') {
            problems.push(format!(
                "line {line}: the comment stands for code that is not there; every example is \
                 whole (10.1, rule 2)"
            ));
        }
    }
    let ingame = in_game_flags(&tokens);
    let lines = example.lua.lines().filter(|l| !l.trim().is_empty()).count();
    let most = most_lines(ingame.contains(&true));
    if !(MIN_LINES..=most).contains(&lines) {
        problems.push(format!(
            "it has {lines} lines; an example has 3 to 12 (16 with an in-game function) \
             (10.1, rule 3)"
        ));
    }
    let own = own_names(&tokens);
    let server_locals = declared(&tokens, |at| !ingame[at]);
    let ingame_locals = declared(&tokens, |at| ingame[at]);
    let mut check = Check {
        index,
        given,
        tokens,
        ingame,
        server_locals,
        ingame_locals,
        taken: BTreeSet::new(),
        own,
        problems: Vec::new(),
    };
    check.run();
    for problem in check.problems {
        if !problems.contains(&problem) {
            problems.push(problem);
        }
    }
    problems
}

/// The example's title, Lua and page as text: whether the Lua is there and parses (the rest of
/// the check needs it to).
fn check_text(example: &Example, problems: &mut Vec<String>) -> bool {
    if example.title.trim().is_empty() {
        problems.push("it has no title".to_owned());
    }
    if example.lua.trim().is_empty() {
        problems.push("it has no `lua` (an example still to be written is `todo = true`)".into());
        return false;
    }
    if let Err(why) = compiles(&example.lua, true) {
        problems.push(why);
        return false;
    }
    for text in [&example.title, &example.lua]
        .into_iter()
        .chain(example.page.as_ref())
    {
        if let Some(word) = names_platform(text) {
            problems.push(format!(
                "it names another platform (`{word}`); examples never do (10.1, rule 9)"
            ));
        }
    }
    if example.lua.to_lowercase().contains("your code here") {
        problems.push("it says \"your code here\"; every example is whole (10.1, rule 2)".into());
    }
    if let Some(page) = &example.page {
        for word in OLD_PAGE {
            if page.contains(word) {
                problems.push(format!(
                    "its page uses `{word}`; a page talks to the server through `Nui` only \
                     (10.1, rule 11)"
                ));
            }
        }
    }
    true
}

/// Whether `code` compiles as a resource's script, without a warning, in Pluto's default mode
/// and, for code that is to stay in what Lua and Pluto share, in compatible mode too.
pub fn compiles(code: &str, both_modes: bool) -> Result<(), String> {
    compiled(code, false)?;
    if both_modes {
        compiled(code, true)?;
    }
    Ok(())
}

/// Whether `code` compiles as a script of a resource in compatible mode or not, without a
/// warning. It is not run.
pub fn compiled(code: &str, compatible: bool) -> Result<(), String> {
    let mode = if compatible { "compatible" } else { "default" };
    let failed = |error: romevi_script::mlua::Error| {
        format!("it does not compile in Pluto's {mode} mode: {error}")
    };
    let sandbox = romevi_script::Sandbox::scratch(compatible).map_err(failed)?;
    let warnings = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = std::sync::Arc::clone(&warnings);
    sandbox.on_warning(Box::new(move |line| {
        if let Ok(mut lines) = kept.lock() {
            lines.push(line);
        }
    }));
    let chunk = sandbox.lua.load(code).set_name("@example");
    chunk.into_function().map_err(failed)?;
    let warned = warnings.lock().map(|lines| lines.join("; "));
    match warned {
        Ok(warned) if !warned.is_empty() => {
            Err(format!("Pluto warns of it in {mode} mode: {warned}"))
        }
        _ => Ok(()),
    }
}

/// Whether each token is inside an in-game function: `InGameFunction(function ... end)`.
fn in_game_flags(tokens: &[Token]) -> Vec<bool> {
    let mut ingame = vec![false; tokens.len()];
    for at in 0..tokens.len() {
        if tokens[at].word("InGameFunction")
            && tokens.get(at + 1).is_some_and(|t| t.sym("("))
            && tokens.get(at + 2).is_some_and(|t| t.word("function"))
            && let Some(end) = block_end(tokens, at + 2)
        {
            for flag in &mut ingame[at + 2..=end] {
                *flag = true;
            }
        }
    }
    ingame
}

/// The field names the example makes itself: a string that is an identifier, a name before `=`.
fn own_names(tokens: &[Token]) -> BTreeSet<String> {
    let identifier = |text: &str| {
        text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    tokens
        .iter()
        .enumerate()
        .filter(|(at, token)| match token.kind {
            TokenKind::Str => identifier(&token.text),
            TokenKind::Name => tokens.get(at + 1).is_some_and(|next| next.sym("=")),
            _ => false,
        })
        .map(|(_, token)| token.text.clone())
        .collect()
}

/// What breaks the brief in `example` of the entry `id`, without starting it.
pub fn check_example(reference: &Reference, id: &str, example: &Example) -> Vec<String> {
    let index = Index::new(reference);
    let given = entries(&reference.api)
        .get(id)
        .map(|entry| given_names(&entry.text))
        .unwrap_or_default();
    check_one(&index, given, example)
}

/// Check the examples `reference` read; start each as a resource when `start`; list the
/// missing ids of the examples files `homes` (every file when none).
pub fn check(
    reference: &Reference,
    start: bool,
    homes: Option<&BTreeSet<String>>,
) -> anyhow::Result<Report> {
    let index = Index::new(reference);
    let entries = entries(&reference.api);
    let mut report = Report::default();
    let mut scripts: Vec<(String, String)> = Vec::new();
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for file in &reference.examples {
        for (id, example) in &file.examples {
            let what = format!("{}: `{id}` \"{}\"", file.path, example.title.trim());
            let Some(entry) = entries.get(id) else {
                continue; // the reference's build named it already
            };
            check_place(&file.path, entry, &what, &mut report);
            *seen.entry(id).or_default() += 1;
            if seen[id.as_str()] == 2 {
                report.problems.push(format!(
                    "{what}: `{id}` has more than one example; the brief asks for one (10.1, \
                     rule 1)"
                ));
            }
            if example.todo {
                if !example.lua.trim().is_empty() {
                    report.problems.push(format!(
                        "{what}: it has its `lua` and still says `todo = true`: remove the todo"
                    ));
                } else {
                    report.todo.push((file.path.clone(), id.clone()));
                }
                continue;
            }
            report.checked += 1;
            for problem in check_one(&index, given_names(&entry.text), example) {
                report.problems.push(format!("{what}: {problem}"));
            }
            scripts.push((what, example.lua.clone()));
        }
    }
    if start && !scripts.is_empty() {
        start_all(&scripts, &mut report)?;
    }
    report.missing = missing(&reference.api, &entries)
        .into_iter()
        .filter(|(home, _)| homes.is_none_or(|homes| homes.contains(home)))
        .collect();
    Ok(report)
}

/// The example `what` of `entry` is in the examples file `path`: beside its entry, or a native's
/// in its domain's file.
fn check_place(path: &str, entry: &Entry, what: &str, report: &mut Report) {
    match (&entry.home, &entry.domain) {
        (Some(home), _) if *home != path => report.problems.push(format!(
            "{what}: its example goes in {home}, beside its entry"
        )),
        (None, Some(domain)) => {
            let stem = path
                .strip_prefix(NATIVE_EXAMPLES)
                .and_then(|rest| rest.strip_prefix('/'))
                .and_then(|rest| rest.strip_suffix(".toml"))
                .map(|stem| stem.split('-').next().unwrap_or_default());
            if stem != Some(domain.to_ascii_lowercase().as_str()) {
                report.problems.push(format!(
                    "{what}: a native's example goes in {NATIVE_EXAMPLES}/{}.toml (its \
                     domain's file)",
                    domain.to_ascii_lowercase()
                ));
            }
        }
        _ => {}
    }
}

/// Each script `(what, lua)` started as a resource: one that does not start without an error
/// is a problem.
fn start_all(scripts: &[(String, String)], report: &mut Report) -> anyhow::Result<()> {
    let lua: Vec<String> = scripts.iter().map(|(_, lua)| lua.clone()).collect();
    let results = romevi_server::reference::start_scripts(&lua)?;
    for ((what, _), result) in scripts.iter().zip(results) {
        if let Some(why) = result {
            report.problems.push(format!(
                "{what}: it does not start as a resource (manifest `scripts = [\"server.lua\"]`) \
                 without an error: {why}"
            ));
        }
    }
    Ok(())
}

/// The ids rule 4 wants an example of that have none: `(file, id)`, by file.
pub(super) fn missing(api: &Api, entries: &BTreeMap<String, Entry>) -> Vec<(String, String)> {
    let mut ids: Vec<(&str, bool)> = Vec::new();
    for class in &api.classes {
        ids.push((&class.id, !class.examples.is_empty()));
        for member in class.functions.iter().chain(&class.methods) {
            ids.push((&member.id, !member.examples.is_empty()));
        }
        for hook in &class.hooks {
            ids.push((&hook.id, !hook.examples.is_empty()));
        }
    }
    let mut missing: Vec<(String, String)> = ids
        .into_iter()
        .filter(|(id, has)| !has && !WITHOUT_EXAMPLE.contains(id))
        .filter_map(|(id, _)| {
            let entry = entries.get(id)?;
            entry
                .required
                .then(|| (entry.home.clone().unwrap_or_default(), id.to_owned()))
        })
        .collect();
    missing.sort();
    missing.dedup();
    missing
}

/// Every id rule 4 wants an example of, with its file: `(file, id)`.
pub fn required(api: &Api) -> Vec<(String, String)> {
    let entries = entries(api);
    let mut all: Vec<(String, String)> = entries
        .iter()
        .filter(|(_, e)| e.required)
        .map(|(id, e)| (e.home.clone().unwrap_or_default(), id.clone()))
        .collect();
    all.sort();
    all
}

/// The whole check, as `--check` and the crate's test run it: every examples file, each example
/// started.
pub fn check_all(root: &std::path::Path) -> anyhow::Result<Report> {
    romevi_server::log::silence();
    let reference = crate::build::reference(root, None)?;
    check(&reference, true, None)
}
