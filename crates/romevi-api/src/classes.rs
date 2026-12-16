// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The classes, groups and value types of the API (docs/design/SCRIPT-API.md, section 8): their
//! reference entries, put together from `[[class]]` and `[[extend]]`, with the shapes, reasons,
//! Lua globals and page members beside them. Checked here:
//!
//! - rule 1, the runtime and the reference agree: every class, function, method, property and
//!   hook the runtime's class helper recorded on a side is described for that side, and the
//!   other way round;
//! - rule 2, naming: classes and members are `PascalCase` (a value type's fields are lower
//!   case), with no two capitals in a row (`Http`, not `HTTP`); hooks start with `On`; a member
//!   that starts with `Is` or `Has` returns one boolean; a property does not start with `Get`; no
//!   two members of a class differ only by case;
//! - rule 3, completeness: every entry has a summary, every parameter and result a type, every
//!   type names a basic type, a class or a shape, every `reasons` word is a `[[reason]]`, every
//!   hook says whether it asks. (That every `see` id exists is checked with the rest, in
//!   `build.rs`.)
use crate::{
    build::Problems,
    docs::{self, Loaded, Param, Return},
    model,
};
use romevi_script::surface::ClassRecord;
use std::collections::{BTreeMap, BTreeSet};

/// Where a class or a member exists.
pub const SIDES: [&str; 2] = ["server", "ingame"];

/// The types every entry may name besides classes and shapes.
const BASIC: [&str; 12] = [
    "nil", "any", "boolean", "number", "integer", "string", "table", "function", "thread",
    "userdata", "self", "reason",
];

pub(crate) struct Built {
    pub classes: Vec<model::Class>,
    pub shapes: Vec<model::Shape>,
    pub reasons: Vec<model::Reason>,
    pub globals: Vec<model::Global>,
    pub page: Vec<model::PageMember>,
}

/// `ref:<kind>/<Class><sep><Name>`, with `@ingame` for an entry only in games of a class the
/// server has too.
fn member_id(
    kind: &str,
    class: &model::Class,
    sep: char,
    name: &str,
    side: Option<&str>,
) -> String {
    let suffix = match side {
        Some("ingame") if class.sides.iter().any(|s| s == "server") => "@ingame",
        _ => "",
    };
    format!("ref:{kind}/{}{sep}{name}{suffix}", class.name)
}

/// The sides of a member: its own, or its class's.
fn member_sides(class: &model::Class, side: Option<&String>) -> Vec<String> {
    match side {
        Some(side) => vec![side.clone()],
        None => class.sides.clone(),
    }
}

fn pascal(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric())
        && !name
            .as_bytes()
            .windows(2)
            .any(|pair| pair[0].is_ascii_uppercase() && pair[1].is_ascii_uppercase())
}

fn camel(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric())
}

pub(crate) fn assemble(
    records: &BTreeMap<&'static str, Vec<ClassRecord>>,
    files: &[Loaded],
    problems: &mut Problems,
) -> Built {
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
            classes.push(class);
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

    let mut shapes = Vec::new();
    let mut reasons = Vec::new();
    let mut globals = Vec::new();
    let mut page = Vec::new();
    for file in files {
        for doc in &file.doc.shape {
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
            shapes.push(model::Shape {
                id: format!("ref:shape/{}", doc.name),
                name: doc.name.clone(),
                summary: doc.summary.trim().to_owned(),
                description: doc.description.trim().to_owned(),
                fields: doc.fields.clone(),
                since: doc.since.clone(),
                see: doc.see.clone(),
                defined_in: file.path.clone(),
            });
        }
        for doc in &file.doc.reason {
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
            reasons.push(model::Reason {
                id: format!("ref:reason/{}", doc.name),
                name: doc.name.clone(),
                summary: doc.summary.trim().to_owned(),
                defined_in: file.path.clone(),
            });
        }
        for doc in &file.doc.global {
            globals.push(model::Global {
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
            });
        }
        for doc in &file.doc.page {
            if !["function", "property"].contains(&doc.kind.as_str()) {
                problems.add(format!(
                    "{}: page member `{}` has kind `{}`; it is function or property",
                    file.path, doc.name, doc.kind
                ));
            }
            page.push(model::PageMember {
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
            });
        }
    }

    // Names every type may use.
    let mut known: BTreeSet<String> = BASIC.iter().map(|s| (*s).to_owned()).collect();
    known.extend(classes.iter().map(|c| c.name.clone()));
    known.extend(shapes.iter().map(|s| s.name.clone()));
    let words: BTreeSet<&str> = reasons.iter().map(|r| r.name.as_str()).collect();
    check_classes(&classes, &known, &words, problems);
    for shape in &shapes {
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
    for reason in &reasons {
        if reason.summary.is_empty() {
            problems.add(format!(
                "{}: reason `{}` has no summary",
                reason.defined_in, reason.name
            ));
        }
    }
    for shape in &shapes {
        if classes.iter().any(|c| c.name == shape.name) {
            problems.add(format!(
                "`{}` is the name of a class and a shape",
                shape.name
            ));
        }
    }
    for side in SIDES {
        let empty = Vec::new();
        check_record(
            side,
            records.get(side).unwrap_or(&empty),
            &classes,
            problems,
        );
    }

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

fn member(
    class: &model::Class,
    doc: &docs::Member,
    kind: &str,
    sep: char,
    path: &str,
) -> model::Member {
    model::Member {
        id: member_id(kind, class, sep, &doc.name, doc.side.as_deref()),
        name: doc.name.clone(),
        sides: member_sides(class, doc.side.as_ref()),
        summary: doc.summary.trim().to_owned(),
        description: doc.description.trim().to_owned(),
        params: doc.params.clone(),
        returns: doc.returns.clone(),
        reasons: doc.reasons.clone(),
        waits: doc.waits,
        since: doc.since.clone(),
        see: doc.see.clone(),
        examples: Vec::new(),
        defined_in: path.to_owned(),
    }
}

fn add_members(
    class: &mut model::Class,
    (properties, functions, methods, hooks): (
        &[docs::Property],
        &[docs::Member],
        &[docs::Member],
        &[docs::Hook],
    ),
    path: &str,
    problems: &mut Problems,
) {
    for doc in properties {
        class.properties.push(model::Property {
            id: member_id("property", class, '.', &doc.name, doc.side.as_deref()),
            name: doc.name.clone(),
            kind: doc.kind.clone(),
            sides: member_sides(class, doc.side.as_ref()),
            summary: doc.summary.trim().to_owned(),
            description: doc.description.trim().to_owned(),
            since: doc.since.clone(),
            see: doc.see.clone(),
            examples: Vec::new(),
            defined_in: path.to_owned(),
        });
    }
    for doc in functions {
        let entry = member(class, doc, "function", '.', path);
        class.functions.push(entry);
    }
    for doc in methods {
        let entry = member(class, doc, "method", ':', path);
        class.methods.push(entry);
    }
    for doc in hooks {
        if doc.asks.is_none() {
            problems.add(format!(
                "{path}: hook `{}.{}` does not say whether it asks (asks = true or false)",
                class.name, doc.name
            ));
        }
        class.hooks.push(model::Hook {
            id: member_id("hook", class, '.', &doc.name, doc.side.as_deref()),
            name: doc.name.clone(),
            sides: member_sides(class, doc.side.as_ref()),
            params: doc.params.clone(),
            args: doc.args.clone(),
            asks: doc.asks.unwrap_or(false),
            summary: doc.summary.trim().to_owned(),
            description: doc.description.trim().to_owned(),
            since: doc.since.clone(),
            see: doc.see.clone(),
            examples: Vec::new(),
            defined_in: path.to_owned(),
        });
    }
    let all_sides = |sides: &[String]| sides.iter().all(|s| class.sides.contains(s));
    let entries = class
        .properties
        .iter()
        .map(|p| (&p.name, &p.sides, &p.defined_in))
        .chain(
            class
                .functions
                .iter()
                .map(|m| (&m.name, &m.sides, &m.defined_in)),
        )
        .chain(
            class
                .methods
                .iter()
                .map(|m| (&m.name, &m.sides, &m.defined_in)),
        )
        .chain(
            class
                .hooks
                .iter()
                .map(|h| (&h.name, &h.sides, &h.defined_in)),
        )
        .collect::<Vec<_>>();
    for (name, sides, _) in &entries {
        if !all_sides(sides) {
            problems.add(format!(
                "{path}: `{}.{name}` is on sides {sides:?}, which its class does not have",
                class.name
            ));
        }
    }
    // Defined twice: the same name on a side, in any of the four kinds. Reported for the file
    // that adds the second, so each problem is reported once.
    let mut seen: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut lower: BTreeMap<(String, String), String> = BTreeMap::new();
    for (name, sides, defined_in) in &entries {
        for side in *sides {
            if let Some(other) = seen.insert(((*name).clone(), side.clone()), (*defined_in).clone())
                && *defined_in == path
            {
                problems.add(format!(
                    "{path}: `{}.{name}` is defined twice for {side} (also in {other})",
                    class.name
                ));
            }
            if let Some(other) =
                lower.insert((name.to_ascii_lowercase(), side.clone()), (*name).clone())
                && other != **name
                && *defined_in == path
            {
                problems.add(format!(
                    "{path}: `{}.{name}` and `{}.{other}` differ only by case",
                    class.name, class.name
                ));
            }
        }
    }
}

fn check_classes(
    classes: &[model::Class],
    known: &BTreeSet<String>,
    reasons: &BTreeSet<&str>,
    problems: &mut Problems,
) {
    for class in classes {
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
        for operator in &class.operators {
            if ![
                "add", "sub", "mul", "div", "unm", "mod", "pow", "concat", "len",
            ]
            .contains(&operator.op.as_str())
            {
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
            let asks = member.name.starts_with("Is") || member.name.starts_with("Has");
            let second = member
                .name
                .chars()
                .nth(if member.name.starts_with("Is") { 2 } else { 3 });
            if asks
                && second.is_some_and(|c| c.is_ascii_uppercase())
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
}

fn check_signature(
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

fn check_type(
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

/// The type names a LuaLS type uses: `Player?`, `Player[]`, `string|number`, `'a'|'b'`,
/// `fun(player: Player, hit: PlayerHit): boolean?`, `table<string, Player>`.
pub fn type_names(text: &str) -> Result<Vec<String>, String> {
    let tokens = tokenize(text)?;
    let mut parser = TypeParser {
        tokens: &tokens,
        at: 0,
        names: Vec::new(),
    };
    parser.union()?;
    if parser.at != tokens.len() {
        return Err(format!("unexpected `{}`", tokens[parser.at]));
    }
    Ok(parser.names)
}

fn tokenize(text: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '\'' || c == '"' {
            let end = chars[i + 1..]
                .iter()
                .position(|d| *d == c)
                .ok_or("a string is not closed")?;
            tokens.push(chars[i..i + end + 2].iter().collect());
            i += end + 2;
        } else if c.is_ascii_alphanumeric() || c == '_' || c == '.' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || "_.".contains(chars[i])) {
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
        } else if c == '[' && chars.get(i + 1) == Some(&']') {
            tokens.push("[]".into());
            i += 2;
        } else if "|?(),:<>".contains(c) {
            tokens.push(c.to_string());
            i += 1;
        } else {
            return Err(format!("`{c}`"));
        }
    }
    Ok(tokens)
}

struct TypeParser<'a> {
    tokens: &'a [String],
    at: usize,
    names: Vec<String>,
}

impl TypeParser<'_> {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.at).map(String::as_str)
    }

    fn expect(&mut self, token: &str) -> Result<(), String> {
        if self.peek() == Some(token) {
            self.at += 1;
            Ok(())
        } else {
            Err(format!("`{token}` expected"))
        }
    }

    fn union(&mut self) -> Result<(), String> {
        self.postfix()?;
        while self.peek() == Some("|") {
            self.at += 1;
            self.postfix()?;
        }
        Ok(())
    }

    fn postfix(&mut self) -> Result<(), String> {
        self.primary()?;
        while matches!(self.peek(), Some("[]" | "?")) {
            self.at += 1;
        }
        Ok(())
    }

    fn primary(&mut self) -> Result<(), String> {
        let token = self.peek().ok_or("a type is missing")?.to_owned();
        self.at += 1;
        if token.starts_with(['\'', '"']) || token.parse::<f64>().is_ok() {
            return Ok(());
        }
        match token.as_str() {
            "(" => {
                self.union()?;
                self.expect(")")
            }
            "fun" => {
                self.expect("(")?;
                while self.peek() != Some(")") {
                    // `name: type`, `name?: type`, `...: type`, or a bare `...`.
                    let name = self.peek().ok_or("`)` expected")?.to_owned();
                    self.at += 1;
                    if name != "..." && !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        return Err(format!("a parameter name, not `{name}`"));
                    }
                    if self.peek() == Some("?") {
                        self.at += 1;
                    }
                    if self.peek() == Some(":") {
                        self.at += 1;
                        self.union()?;
                    }
                    if self.peek() == Some(",") {
                        self.at += 1;
                    }
                }
                self.expect(")")?;
                if self.peek() == Some(":") {
                    self.at += 1;
                    self.union()?;
                    while self.peek() == Some(",") {
                        self.at += 1;
                        self.union()?;
                    }
                }
                Ok(())
            }
            "table" if self.peek() == Some("<") => {
                self.at += 1;
                self.union()?;
                self.expect(",")?;
                self.union()?;
                self.expect(">")
            }
            "..." => Ok(()),
            name if name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_.".contains(c)) =>
            {
                self.names.push(name.to_owned());
                Ok(())
            }
            other => Err(format!("unexpected `{other}`")),
        }
    }
}

/// Rule 1 for one side: the runtime's record and the reference's classes on `side` agree.
fn check_record(
    side: &str,
    record: &[ClassRecord],
    classes: &[model::Class],
    problems: &mut Problems,
) {
    let on_side = |sides: &[String]| sides.iter().any(|s| s == side);
    for found in record {
        let Some(class) = classes
            .iter()
            .find(|c| c.name == found.name && on_side(&c.sides))
        else {
            problems.add(format!(
                "{side} scripts have class `{}`, which no [[class]] with side \"{side}\" \
                 describes: add one beside the Lua file that declares it",
                found.name
            ));
            continue;
        };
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
        let names = |list: Vec<(&String, &Vec<String>)>| -> BTreeSet<String> {
            list.into_iter()
                .filter(|(_, sides)| on_side(sides))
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
    for class in classes.iter().filter(|c| on_side(&c.sides)) {
        if !record.iter().any(|r| r.name == class.name) {
            problems.add(format!(
                "{}: class `{}` is described for {side}, but {side} scripts do not have it",
                class.defined_in, class.name
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{assemble, type_names};
    use crate::{
        build::Problems,
        docs::{DocFile, Loaded},
    };
    use romevi_script::surface::ClassRecord;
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
}
