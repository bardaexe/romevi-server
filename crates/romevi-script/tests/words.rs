// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The words of everything ROME VI ships (rule 5 of the reference's checks):
//!
//! - No tracked file names another platform. The porting material the owner kept is the
//!   exception (the porting pages, the porting guide and the porting skill), and so are the
//!   design notes, which have to name what they replaced.
//! - What the docs site shows never sends the reader to a file of the repository: no page of the
//!   site and no description in the reference names one.
//! - Every code block of the site and of the skills is in the API as the reference has it:
//!   Lua that compiles, whose every class, function, method, property, hook and native exists
//!   on the side where it is used, and pages' JavaScript that uses only the page's `Nui`.
//!   Every `ref:` link names an entry of the reference, and every link between pages a page.
//!
//! The reference is `docs/api/romevi-api.json`, as `cargo run -p romevi-api` writes it.
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every file git tracks, and those it would (new, not ignored), by its path from the root
/// with `/`. A file deleted from the work tree is left out.
fn tracked() -> Vec<String> {
    let output = std::process::Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(root())
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git ls-files failed");
    String::from_utf8(output.stdout)
        .unwrap()
        .split('\0')
        .filter(|path| !path.is_empty() && root().join(path).exists())
        .map(str::to_owned)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn read(path: &str) -> Option<String> {
    let bytes = std::fs::read(root().join(path)).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes)
        .ok()
        .map(|text| text.replace("\r\n", "\n"))
}

/// The porting material the owner kept: the only files that may name another platform, and
/// whose code blocks may show that platform's code (a block whose info string is `lua before`).
fn porting(path: &str) -> bool {
    path == "docs/site/developers/porting.md"
        || (path.starts_with("docs/site/developers/porting-") && path.ends_with(".md"))
        || path == "docs/PORTING.md"
        || path.starts_with("tools/skills/port-fivem-resource/")
}

/// Other platforms' names, lower case. Spelt in pieces so that this file passes its own check.
const PLATFORMS: &[&str] = &[
    concat!("five", "m"),
    concat!("cf", "x"),
    concat!("citizen", "fx"),
    concat!("red", "m"),
    concat!("alt", ":v"),
    concat!("al", "tv"),
    concat!("rage", "mp"),
    concat!("rage", ":mp"),
    concat!("rage", " mp"),
    concat!("sa", "-mp"),
    concat!("open", ".mp"),
    concat!("multi theft", " auto"),
    concat!("tx", "admin"),
    concat!("fx", "manifest"),
];

/// The porting skill's own name, which a file may use to point at it.
const PORTING_SKILL: &str = concat!("port-", "five", "m", "-resource");

fn word_at(text: &str, at: usize, len: usize) -> bool {
    let before = text[..at].chars().next_back();
    let after = text[at + len..].chars().next();
    !before.is_some_and(|c| c.is_ascii_alphanumeric())
        && !after.is_some_and(|c| c.is_ascii_alphanumeric())
}

/// The other platforms `text` names.
fn platforms_in(text: &str) -> Vec<&'static str> {
    let lower = text.to_lowercase().replace(PORTING_SKILL, "");
    PLATFORMS
        .iter()
        .copied()
        .filter(|word| {
            lower
                .match_indices(word)
                .any(|(at, found)| word_at(&lower, at, found.len()))
        })
        .collect()
}

/// The converter that was deleted: nothing names it, the porting material included.
const CONVERTER: &str = concat!("convert-", "five", "m");

#[test]
fn no_tracked_file_names_another_platform() {
    let mut found = Vec::new();
    for path in tracked() {
        if path.starts_with("docs/design/") {
            continue;
        }
        let Some(text) = read(&path) else { continue };
        for (number, line) in text.lines().enumerate() {
            if line.to_lowercase().contains(CONVERTER) {
                found.push(format!("{path}:{}: the deleted converter", number + 1));
            }
        }
        if porting(&path) {
            continue;
        }
        for (number, line) in text.lines().enumerate() {
            let words = platforms_in(line);
            if !words.is_empty() {
                found.push(format!("{path}:{}: {}", number + 1, words.join(", ")));
            }
        }
    }
    assert!(
        found.is_empty(),
        "these lines name another platform (only the porting material may):\n{}",
        found.join("\n")
    );
}

/// The repository's files that `text` names: a path under `docs/`, `tools/` or `crates/`,
/// `README.md`, `Cargo.toml`, or a source file (a server owner's own files are `.toml` too).
fn repository_paths_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for prefix in ["docs/", "tools/", "crates/"] {
        for (at, _) in text.match_indices(prefix) {
            let before = text[..at].chars().next_back();
            if !before.is_some_and(|c| c.is_ascii_alphanumeric() || "/.-_".contains(c)) {
                let end = text[at..]
                    .find(|c: char| c.is_whitespace() || "`)]'\",".contains(c))
                    .map_or(text.len(), |end| at + end);
                found.push(text[at..end].to_owned());
            }
        }
    }
    let whole = ["README.md", "Cargo.toml"].into_iter();
    found.extend(whole.filter(|f| text.contains(f)).map(str::to_owned));
    for extension in [".rs", ".api.toml", ".examples.toml"] {
        for (at, _) in text.match_indices(extension) {
            let before = text[..at].chars().next_back();
            let after = text[at + extension.len()..].chars().next();
            if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '*')
                && !after.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                let start = text[..at]
                    .rfind(|c: char| c.is_whitespace() || "`(['\"".contains(c))
                    .map_or(0, |start| start + 1);
                found.push(text[start..at + extension.len()].to_owned());
            }
        }
    }
    found
}

fn site_pages() -> Vec<String> {
    tracked()
        .into_iter()
        .filter(|path| path.starts_with("docs/site/") && path.ends_with(".md"))
        .collect()
}

fn reference() -> Value {
    serde_json::from_str(&read("docs/api/romevi-api.json").expect("the reference")).unwrap()
}

#[test]
fn what_the_portal_shows_names_no_repository_file() {
    let mut found = Vec::new();
    for path in site_pages() {
        let text = read(&path).unwrap();
        for (number, line) in text.lines().enumerate() {
            for named in repository_paths_in(line) {
                found.push(format!("{path}:{}: {named}", number + 1));
            }
        }
    }
    // The reference's descriptions, which its pages and the MCP show. Where an entry is
    // defined, the natives' table and their old pages are data for the tools, not text.
    fn walk(value: &Value, at: &str, found: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, value) in map {
                    let here = format!("{at}.{key}");
                    if key == "defined_in" || key == "docs_page" || here == ".natives.source" {
                        continue;
                    }
                    walk(value, &here, found);
                }
            }
            Value::Array(list) => {
                for (index, value) in list.iter().enumerate() {
                    walk(value, &format!("{at}[{index}]"), found);
                }
            }
            Value::String(text) => {
                for named in repository_paths_in(text) {
                    found.push(format!("docs/api/romevi-api.json {at}: {named}"));
                }
            }
            _ => {}
        }
    }
    walk(&reference(), "", &mut found);
    assert!(
        found.is_empty(),
        "the portal shows these, and they name a file of the repository: say what is needed \
         in place, or link to a page of the site\n{}",
        found.join("\n")
    );
}

// ---------------------------------------------------------------------------------------------
// The name check of code blocks.

/// What the reference says a script can name.
struct Api {
    /// Every id of the reference.
    ids: BTreeSet<String>,
    /// Class name → its entry.
    classes: BTreeMap<String, Value>,
    /// Domain → its callable natives' names and parameter counts.
    natives: BTreeMap<String, BTreeMap<String, usize>>,
    /// The page's `Nui` members.
    page: BTreeSet<String>,
    /// Manifest keys and their other spellings.
    manifest: BTreeSet<String>,
    /// Lua's own globals and their members (`string.format`), by side.
    baseline: BTreeMap<Side, BTreeSet<String>>,
    /// The `[[global]]`s by side (`print`, `require`).
    globals: BTreeMap<Side, BTreeSet<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    Server,
    Ingame,
}

impl Side {
    fn word(self) -> &'static str {
        match self {
            Side::Server => "server",
            Side::Ingame => "ingame",
        }
    }
}

fn sides_of(entry: &Value) -> Vec<String> {
    entry["sides"]
        .as_array()
        .map(|sides| {
            sides
                .iter()
                .filter_map(|side| side.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn on(entry: &Value, side: Side) -> bool {
    let sides = sides_of(entry);
    sides.is_empty() || sides.iter().any(|s| s == side.word())
}

impl Api {
    fn load() -> Api {
        let api = reference();
        let mut ids = BTreeSet::new();
        fn collect(value: &Value, ids: &mut BTreeSet<String>) {
            match value {
                Value::Object(map) => {
                    if let Some(Value::String(id)) = map.get("id")
                        && id.starts_with("ref:")
                    {
                        ids.insert(id.clone());
                    }
                    map.values().for_each(|value| collect(value, ids));
                }
                Value::Array(list) => list.iter().for_each(|value| collect(value, ids)),
                _ => {}
            }
        }
        collect(&api, &mut ids);
        let classes = api["classes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|class| (class["name"].as_str().unwrap().to_owned(), class.clone()))
            .collect();
        let mut natives: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
        for native in api["natives"]["entries"].as_array().unwrap() {
            if !native["refused"].is_null() {
                continue;
            }
            let (Some(domain), Some(name)) = (native["domain"].as_str(), native["name"].as_str())
            else {
                continue;
            };
            let count = native["params"].as_array().map_or(0, Vec::len);
            natives
                .entry(domain.to_owned())
                .or_default()
                .insert(name.to_owned(), count);
        }
        let page = api["page"]
            .as_array()
            .unwrap()
            .iter()
            .map(|member| member["name"].as_str().unwrap().to_owned())
            .collect();
        let mut manifest = BTreeSet::new();
        for key in api["manifest"].as_array().unwrap() {
            manifest.insert(key["name"].as_str().unwrap().to_owned());
            for alias in key["aliases"].as_array().into_iter().flatten() {
                manifest.insert(alias.as_str().unwrap().to_owned());
            }
        }
        let names = |list: Vec<romevi_script::surface::Global>| {
            list.into_iter()
                .map(|global| global.name)
                .collect::<BTreeSet<_>>()
        };
        let baseline = BTreeMap::from([
            (
                Side::Server,
                names(romevi_script::surface::baseline_server().unwrap()),
            ),
            (
                Side::Ingame,
                names(romevi_script::surface::baseline_game().unwrap()),
            ),
        ]);
        let mut globals: BTreeMap<Side, BTreeSet<String>> = BTreeMap::new();
        for global in api["globals"].as_array().unwrap() {
            for side in [Side::Server, Side::Ingame] {
                if on(global, side) {
                    globals
                        .entry(side)
                        .or_default()
                        .insert(global["name"].as_str().unwrap().to_owned());
                }
            }
        }
        Api {
            ids,
            classes,
            natives,
            page,
            manifest,
            baseline,
            globals,
        }
    }

    /// The class and the classes it extends, nearest first.
    fn lineage(&self, name: &str) -> Vec<&Value> {
        let mut lineage = Vec::new();
        let mut next = Some(name.to_owned());
        while let Some(name) = next {
            let Some(class) = self.classes.get(&name) else {
                break;
            };
            lineage.push(class);
            next = class["extends"].as_str().map(str::to_owned);
        }
        lineage
    }

    /// Whether `Class.member` exists on `side`: a function, a property or a hook.
    fn has_dot(&self, class: &str, member: &str, side: Side) -> bool {
        self.lineage(class).iter().any(|class| {
            ["functions", "properties", "hooks"].iter().any(|list| {
                class[*list]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|entry| entry["name"] == member && on(entry, side))
            })
        })
    }

    /// Whether any class has a method `name` on `side`.
    fn has_method(&self, name: &str, side: Side) -> bool {
        self.classes.values().any(|class| {
            on(class, side)
                && class["methods"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|entry| entry["name"] == name && on(entry, side))
        })
    }

    /// Whether any class has a property `name` on `side`.
    fn has_property(&self, name: &str, side: Side) -> bool {
        self.classes.values().any(|class| {
            class["properties"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|entry| entry["name"] == name && on(entry, side))
        })
    }

    fn global_class(&self, name: &str) -> Option<&Value> {
        self.classes
            .get(name)
            .filter(|class| class["global"].as_bool() == Some(true))
    }
}

// --- A small Lua lexer: names, punctuation, strings and numbers, comments dropped. ----------

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Punct(String),
    Str,
    Number,
}

fn long_bracket(chars: &[char], at: usize) -> Option<usize> {
    // `[`, any `=`, `[`: returns the level.
    if chars.get(at) != Some(&'[') {
        return None;
    }
    let mut level = 0;
    while chars.get(at + 1 + level) == Some(&'=') {
        level += 1;
    }
    (chars.get(at + 1 + level) == Some(&'[')).then_some(level)
}

fn skip_long(chars: &[char], mut at: usize, level: usize) -> usize {
    while at < chars.len() {
        if chars[at] == ']' {
            let mut equals = 0;
            while chars.get(at + 1 + equals) == Some(&'=') {
                equals += 1;
            }
            if equals == level && chars.get(at + 1 + equals) == Some(&']') {
                return at + 2 + equals;
            }
        }
        at += 1;
    }
    at
}

fn lex(code: &str) -> Vec<Token> {
    let chars: Vec<char> = code.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        if c.is_whitespace() {
            at += 1;
        } else if c == '-' && chars.get(at + 1) == Some(&'-') {
            at += 2;
            if let Some(level) = long_bracket(&chars, at) {
                at = skip_long(&chars, at + level + 2, level);
            } else {
                while at < chars.len() && chars[at] != '\n' {
                    at += 1;
                }
            }
        } else if let Some(level) = long_bracket(&chars, at) {
            at = skip_long(&chars, at + level + 2, level);
            tokens.push(Token::Str);
        } else if c == '\'' || c == '"' {
            at += 1;
            while at < chars.len() && chars[at] != c && chars[at] != '\n' {
                if chars[at] == '\\' {
                    at += 1;
                }
                at += 1;
            }
            at += 1;
            tokens.push(Token::Str);
        } else if c.is_ascii_digit()
            || (c == '.' && chars.get(at + 1).is_some_and(char::is_ascii_digit))
        {
            while at < chars.len()
                && (chars[at].is_ascii_alphanumeric()
                    || chars[at] == '_'
                    || (chars[at] == '.' && chars.get(at + 1) != Some(&'.'))
                    || ((chars[at] == '-' || chars[at] == '+')
                        && matches!(chars[at - 1], 'e' | 'E' | 'p' | 'P')))
            {
                at += 1;
            }
            tokens.push(Token::Number);
        } else if c.is_alphabetic() || c == '_' {
            let start = at;
            while at < chars.len() && (chars[at].is_alphanumeric() || chars[at] == '_') {
                at += 1;
            }
            tokens.push(Token::Name(chars[start..at].iter().collect()));
        } else {
            let two: String = chars[at..(at + 2).min(chars.len())].iter().collect();
            let three: String = chars[at..(at + 3).min(chars.len())].iter().collect();
            if three == "..." {
                tokens.push(Token::Punct(three));
                at += 3;
            } else if ["==", "~=", "<=", ">=", "..", "::", "//", "<<", ">>"].contains(&two.as_str())
            {
                tokens.push(Token::Punct(two));
                at += 2;
            } else {
                tokens.push(Token::Punct(c.to_string()));
                at += 1;
            }
        }
    }
    tokens
}

const KEYWORDS: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

fn name(token: Option<&Token>) -> Option<&str> {
    match token {
        Some(Token::Name(name)) if !KEYWORDS.contains(&name.as_str()) => Some(name),
        _ => None,
    }
}

fn punct(token: Option<&Token>, what: &str) -> bool {
    matches!(token, Some(Token::Punct(p)) if p == what)
}

fn keyword(token: Option<&Token>, what: &str) -> bool {
    matches!(token, Some(Token::Name(n)) if n == what)
}

/// The names a block declares anywhere: locals, functions, parameters, loop variables, and
/// globals it assigns (`Label = InGameFunction(...)`: a global's name is how one in-game function
/// calls another).
fn declared(tokens: &[Token]) -> BTreeSet<String> {
    let mut names = BTreeSet::from(["self".to_owned(), "_".to_owned()]);
    let mut at = 0;
    while at < tokens.len() {
        let here = tokens.get(at);
        // `Name = ...` as a statement: not a field of a table (`{ x = 1, y = 2 }`) or of a value
        // (`a.b = 1`).
        if let Some(n) = name(here)
            && punct(tokens.get(at + 1), "=")
            && !matches!(
                at.checked_sub(1).and_then(|before| tokens.get(before)),
                Some(Token::Punct(p)) if ["{", ",", ".", ":", "[", ";"].contains(&p.as_str())
            )
        {
            names.insert(n.to_owned());
        }
        if keyword(here, "local") && keyword(tokens.get(at + 1), "function") {
            if let Some(n) = name(tokens.get(at + 2)) {
                names.insert(n.to_owned());
            }
        } else if keyword(here, "local") || keyword(here, "for") {
            let mut i = at + 1;
            while let Some(n) = name(tokens.get(i)) {
                names.insert(n.to_owned());
                i += 1;
                if punct(tokens.get(i), "<") {
                    i += 3; // <const>, <close>
                }
                if !punct(tokens.get(i), ",") {
                    break;
                }
                i += 1;
            }
        } else if keyword(here, "function") {
            let mut i = at + 1;
            // `function name(` declares `name`; `function a.b(` and `a:b(` declare nothing.
            if let Some(n) = name(tokens.get(i))
                && punct(tokens.get(i + 1), "(")
            {
                names.insert(n.to_owned());
            }
            while i < tokens.len() && !punct(tokens.get(i), "(") {
                i += 1;
            }
            i += 1;
            while let Some(n) = name(tokens.get(i)) {
                names.insert(n.to_owned());
                i += 1;
                if !punct(tokens.get(i), ",") {
                    break;
                }
                i += 1;
            }
        }
        at += 1;
    }
    names
}

/// How many arguments a call that opens at `open` (a `(`) has.
fn argument_count(tokens: &[Token], open: usize) -> usize {
    let mut depth = 0;
    let mut count = 0;
    let mut any = false;
    for token in &tokens[open..] {
        match token {
            Token::Punct(p) if p == "(" || p == "{" || p == "[" => {
                depth += 1;
                if depth > 1 {
                    any = true;
                }
            }
            Token::Punct(p) if p == ")" || p == "}" || p == "]" => {
                depth -= 1;
                if depth == 0 {
                    return if any { count + 1 } else { 0 };
                }
            }
            Token::Punct(p) if p == "," && depth == 1 => count += 1,
            _ => any = true,
        }
    }
    count
}

/// What is wrong with the names of one Lua block.
fn check_lua(api: &Api, code: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let tokens = lex(code);
    let locals = declared(&tokens);

    // A manifest: only its keys.
    if let Some(first) = name(tokens.first())
        && (api.manifest.contains(first) || !locals.contains(first) && first.contains('_'))
        && !api.classes.contains_key(first)
        && !api.baseline[&Side::Server].contains(first)
    {
        for (index, token) in tokens.iter().enumerate() {
            if let Some(n) = name(Some(token))
                && !punct(tokens.get(index.wrapping_sub(1)), "=")
                && index > 0
                && !matches!(tokens.get(index - 1), Some(Token::Punct(p)) if p == "{" || p == ",")
                && !api.manifest.contains(n)
            {
                problems.push(format!("`{n}` is not a key of the manifest"));
            }
        }
        if !api.manifest.contains(first) {
            problems.push(format!("`{first}` is not a key of the manifest"));
        }
        return problems;
    }

    // Where in-game functions are, by block depth.
    let mut depth = 0usize;
    let mut ingame_until: Option<usize> = None;
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        let side = if ingame_until.is_some() {
            Side::Ingame
        } else {
            Side::Server
        };
        match token {
            Token::Name(n) if n == "function" => {
                if ingame_until.is_none()
                    && punct(tokens.get(index.wrapping_sub(1)), "(")
                    && keyword(tokens.get(index.wrapping_sub(2)), "InGameFunction")
                {
                    ingame_until = Some(depth);
                }
                depth += 1;
            }
            Token::Name(n) if n == "if" || n == "do" || n == "repeat" => depth += 1,
            Token::Name(n) if n == "end" || n == "until" => {
                depth = depth.saturating_sub(1);
                if ingame_until == Some(depth) {
                    ingame_until = None;
                }
            }
            _ => {}
        }
        let previous = index.checked_sub(1).and_then(|i| tokens.get(i));
        let after_member = punct(previous, ".") || punct(previous, ":") || punct(previous, "::");
        // A method anywhere: `x:Name(`. Lua's own (`('x'):format`) are lower case.
        if punct(previous, ":")
            && let Some(n) = name(Some(token))
            && n.starts_with(char::is_uppercase)
            && !api.has_method(n, side)
        {
            problems.push(format!(
                "`:{n}` is not a method of any class ({})",
                side.word()
            ));
        }
        let Some(head) = name(Some(token)) else {
            index += 1;
            continue;
        };
        if after_member {
            // `x.Native...` on a variable: the natives of a player's game.
            if head == "Native"
                && punct(previous, ".")
                && side == Side::Server
                && index >= 2
                && matches!(tokens.get(index - 2), Some(Token::Name(_)))
            {
                let mut at = index + 1;
                if punct(tokens.get(at), ".") && keyword(tokens.get(at + 1), "Await") {
                    at += 2;
                }
                problems.extend(check_native(api, &tokens, at, "player.Native"));
            } else if punct(previous, ".")
                && head.starts_with(char::is_uppercase)
                && head != "Native"
                && index >= 2
                && keyword(tokens.get(index - 2), "player")
                && !api.has_property(head, side)
            {
                problems.push(format!("`player.{head}` is not a property of a player"));
            }
            index += 1;
            continue;
        }
        // A key of a table constructor: `{ timeout = 5000 }`.
        if punct(tokens.get(index + 1), "=")
            && matches!(previous, Some(Token::Punct(p)) if p == "{" || p == "," || p == ";")
        {
            index += 1;
            continue;
        }
        if locals.contains(head) {
            index += 1;
            continue;
        }
        if let Some(class) = api.global_class(head) {
            if !on(class, side) {
                problems.push(format!("`{head}` does not exist {}", place(side)));
            } else if head == "Native" {
                if punct(tokens.get(index + 1), ".") {
                    match name(tokens.get(index + 2)) {
                        Some("Out" | "Struct") => {}
                        Some(_) if side == Side::Server => problems.push(
                            "`Native.<Domain>` runs only in an in-game function; on the server \
                             it is `player.Native.<Domain>`"
                                .to_owned(),
                        ),
                        _ => problems.extend(check_native(api, &tokens, index + 1, "Native")),
                    }
                }
            } else if punct(tokens.get(index + 1), ":") {
                if let Some(member) = name(tokens.get(index + 2)) {
                    problems.push(format!(
                        "`{head}:{member}`: a class's functions are called with a dot"
                    ));
                }
            } else if punct(tokens.get(index + 1), ".")
                && let Some(member) = name(tokens.get(index + 2))
                && !api.has_dot(head, member, side)
            {
                problems.push(format!("`{head}.{member}` does not exist {}", place(side)));
            }
        } else if api.globals[&side].contains(head) {
        } else if api.baseline[&side].contains(head) {
            if punct(tokens.get(index + 1), ".")
                && let Some(member) = name(tokens.get(index + 2))
                && !api.baseline[&side].contains(&format!("{head}.{member}"))
            {
                problems.push(format!("`{head}.{member}` is not Lua's {}", place(side)));
            }
        } else {
            problems.push(format!(
                "`{head}` is not a name that exists {}",
                place(side)
            ));
        }
        index += 1;
    }
    problems.sort();
    problems.dedup();
    problems
}

fn place(side: Side) -> &'static str {
    match side {
        Side::Server => "in a server script",
        Side::Ingame => "in an in-game function",
    }
}

/// `.<Domain>.<NAME>(...)` from `at` (the `.` after `Native`).
fn check_native(api: &Api, tokens: &[Token], at: usize, form: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !punct(tokens.get(at), ".") {
        return problems;
    }
    let Some(domain) = name(tokens.get(at + 1)) else {
        return problems;
    };
    let Some(natives) = api.natives.get(domain) else {
        problems.push(format!("`{form}.{domain}` is not a domain of natives"));
        return problems;
    };
    if !punct(tokens.get(at + 2), ".") {
        return problems;
    }
    let Some(native) = name(tokens.get(at + 3)) else {
        return problems;
    };
    match natives.get(native) {
        None => problems.push(format!("`{form}.{domain}.{native}` is not a native")),
        Some(&count) if punct(tokens.get(at + 4), "(") => {
            let given = argument_count(tokens, at + 4);
            if given != count {
                problems.push(format!(
                    "`{form}.{domain}.{native}` takes {count} arguments, not {given}"
                ));
            }
        }
        Some(_) => {}
    }
    problems
}

/// What is wrong with the names of a page's JavaScript: only `Nui.call`, `Nui.onMessage` and
/// `Nui.resource` are ROME VI's.
fn check_page(api: &Api, code: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (at, _) in code.match_indices("Nui.") {
        if !word_at(code, at, 3) {
            continue;
        }
        let member: String = code[at + 4..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !api.page.contains(&member) {
            problems.push(format!(
                "`Nui.{member}` is not a member of the page's `Nui`"
            ));
        }
    }
    problems
}

/// A fenced block: its info string, its first line's number and its text.
struct Block {
    info: String,
    line: usize,
    code: String,
}

fn blocks(text: &str) -> Vec<Block> {
    let mut found = Vec::new();
    let mut open: Option<(String, usize, String, usize)> = None;
    for (number, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        match &mut open {
            None => {
                if let Some(info) = trimmed.strip_prefix("```") {
                    open = Some((info.trim().to_owned(), number + 2, String::new(), indent));
                }
            }
            Some((info, start, code, indent)) => {
                if trimmed.starts_with("```") {
                    found.push(Block {
                        info: std::mem::take(info),
                        line: *start,
                        code: std::mem::take(code),
                    });
                    open = None;
                } else {
                    let strip = line.len().min(*indent);
                    let line = if line[..strip].trim().is_empty() {
                        &line[strip..]
                    } else {
                        line
                    };
                    code.push_str(line);
                    code.push('\n');
                }
            }
        }
    }
    found
}

/// `(target)` of each Markdown link outside code blocks.
fn links(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut in_code = false;
    for (number, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        for (at, _) in line.match_indices("](") {
            let rest = &line[at + 2..];
            if let Some(end) = rest.find(')') {
                found.push((number + 1, rest[..end].trim().to_owned()));
            }
        }
    }
    found
}

#[test]
fn code_and_links_of_the_site_and_the_skills_name_what_exists() {
    let api = Api::load();
    let mut problems = Vec::new();
    let files: Vec<String> = tracked()
        .into_iter()
        .filter(|path| {
            (path.starts_with("docs/site/") || path.starts_with("tools/skills/"))
                && path.ends_with(".md")
        })
        .collect();
    for path in &files {
        let text = read(path).unwrap();
        for block in blocks(&text) {
            let mut words = block.info.split_whitespace();
            let language = words.next().unwrap_or("");
            if words.any(|word| word == "before") || block.code.starts_with("-- pluto") {
                continue;
            }
            let mut report = |problem: String| {
                problems.push(format!("{path}:{}: {problem}", block.line));
            };
            match language {
                "lua" => {
                    let lua = romevi_script::Sandbox::scratch(false).unwrap().lua;
                    if let Err(error) = lua.load(&block.code).set_name("block").into_function() {
                        report(format!("does not compile: {error}"));
                        continue;
                    }
                    for problem in check_lua(&api, &block.code) {
                        report(problem);
                    }
                }
                "js" | "javascript" | "html" => {
                    for problem in check_page(&api, &block.code) {
                        report(problem);
                    }
                }
                _ => {}
            }
        }
        for (line, target) in links(&text) {
            let target = target.split_whitespace().next().unwrap_or("").to_owned();
            if let Some(id) = target.strip_prefix("ref:") {
                let id = format!("ref:{}", id.split('#').next().unwrap());
                if !api.ids.contains(&id) {
                    problems.push(format!("{path}:{line}: `{id}` is not in the reference"));
                }
            } else if path.starts_with("docs/site/")
                && !target.contains("://")
                && !target.starts_with('#')
                && !target.starts_with("mailto:")
                && !target.starts_with('/')
            {
                let file = target.split('#').next().unwrap();
                let base = Path::new(path).parent().unwrap();
                let mut resolved = PathBuf::new();
                for part in base.join(file).components() {
                    match part {
                        std::path::Component::ParentDir => {
                            resolved.pop();
                        }
                        std::path::Component::CurDir => {}
                        other => resolved.push(other),
                    }
                }
                let resolved = resolved.to_string_lossy().replace('\\', "/");
                if !resolved.starts_with("docs/site/") || !files.contains(&resolved) {
                    problems.push(format!(
                        "{path}:{line}: `{target}` is not a page of the site"
                    ));
                }
            }
        }
    }
    assert!(
        problems.is_empty(),
        "code blocks and links that name what does not exist:\n{}",
        problems.join("\n")
    );
}

/// The site's navigation lists every page of the site once, and only pages that exist.
#[test]
fn the_navigation_lists_every_page() {
    let nav = read("docs/site/_nav.yml").expect("docs/site/_nav.yml");
    let mut listed = BTreeSet::new();
    let mut problems = Vec::new();
    for line in nav.lines() {
        let line = line.trim();
        let page = line
            .strip_prefix("- ")
            .filter(|page| page.ends_with(".md"))
            .or_else(|| line.strip_prefix("path: "));
        if let Some(page) = page {
            let path = format!("docs/site/{page}");
            if !listed.insert(path.clone()) {
                problems.push(format!("{page} is listed twice"));
            }
        }
    }
    let pages: BTreeSet<String> = site_pages().into_iter().collect();
    for page in pages.difference(&listed) {
        problems.push(format!("{page} is not in docs/site/_nav.yml"));
    }
    for page in listed.difference(&pages) {
        problems.push(format!(
            "docs/site/_nav.yml lists {page}, which is not a page"
        ));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_name_check_catches_what_it_should() {
    let api = Api::load();
    let fine = r#"
local money = {}
local showHealth = InGameFunction(function(colour)
    while true do
        local ped = Native.Player.PLAYER_PED_ID()
        Nui.Send({ health = Native.Entity.GET_ENTITY_HEALTH(ped), colour = colour })
        Thread.Wait(500)
    end
end)
Player.OnSpawned(function(player)
    showHealth:Run(player, 'green')
    player:SetArmour(100)
    player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
    local health = player.Native.Await.Entity.GET_ENTITY_HEALTH(player)
    money[player] = 500
    print(('%s'):format(player.Name), health, string.format('%d', 1))
end)
"#;
    assert_eq!(check_lua(&api, fine), Vec::<String>::new());
    for (bad, says) in [
        ("GetPlayers()", "`GetPlayers` is not a name"),
        ("Player.GetName(1)", "`Player.GetName` does not exist"),
        (
            "Player.OnJoining(function(p) p:Teleport() end)",
            "`:Teleport`",
        ),
        (
            "Native.Ped.CLEAR_PED_BLOOD_DAMAGE(1)",
            "runs only in an in-game function",
        ),
        (
            "Player.OnSpawned(function(p) p.Native.Ped.NOPE(p) end)",
            "`player.Native.Ped.NOPE` is not a native",
        ),
        (
            "InGameFunction(function() Player.All() end)",
            "`Player` does not exist in an in-game function",
        ),
        (
            "Player.OnSpawned(function(p) p.Native.Ped.CLEAR_PED_BLOOD_DAMAGE() end)",
            "takes 1",
        ),
    ] {
        let problems = check_lua(&api, bad);
        assert!(
            problems.iter().any(|p| p.contains(says)),
            "{bad}: {problems:?}"
        );
    }
    assert!(check_lua(&api, "scripts { 'server.lua' }\nui_page 'ui/index.html'").is_empty());
    assert!(!check_lua(&api, "server_script 'server.lua'").is_empty());
    assert!(check_page(&api, "Nui.onMessage((d) => {}); Nui.call('x')").is_empty());
    assert!(!check_page(&api, "Nui.send('x')").is_empty());
    assert!(platforms_in(concat!("as on Five", "M")).len() == 1);
    assert!(platforms_in(PORTING_SKILL).is_empty());
    assert!(platforms_in("desiredmoveblendratio").is_empty());
    assert_eq!(
        repository_paths_in("see docs/HOSTING.md"),
        ["docs/HOSTING.md"]
    );
    assert!(repository_paths_in("https://example.com/docs/x and ../owners/install.md").is_empty());
    assert_eq!(repository_paths_in("in `host.rs`"), ["host.rs"]);
}
