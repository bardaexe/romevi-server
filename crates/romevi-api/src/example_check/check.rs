// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One example, token by token: its names, fields, strings and positions.

use super::*;
use crate::docs::Param;
use std::collections::BTreeSet;

pub(super) struct Check<'a, 'r> {
    pub(super) index: &'a Index<'r>,
    pub(super) given: BTreeSet<String>,
    pub(super) tokens: Vec<Token>,
    /// Whether each token is inside an in-game function.
    pub(super) ingame: Vec<bool>,
    pub(super) server_locals: BTreeSet<String>,
    pub(super) ingame_locals: BTreeSet<String>,
    /// Tokens a native's call took.
    pub(super) taken: BTreeSet<usize>,
    /// Field names the example makes itself: a table's keys, an export's name (`'Balance'`).
    pub(super) own: BTreeSet<String>,
    pub(super) problems: Vec<String>,
}

impl<'a, 'r> Check<'a, 'r> {
    pub(super) fn side(&self, at: usize) -> &'a Side {
        if self.ingame.get(at).copied().unwrap_or(false) {
            &self.index.ingame
        } else {
            &self.index.server
        }
    }

    pub(super) fn local(&self, at: usize, name: &str) -> bool {
        if self.ingame[at] {
            self.ingame_locals.contains(name)
        } else {
            self.server_locals.contains(name)
        }
    }

    pub(super) fn problem(&mut self, at: usize, text: String) {
        let line = self.tokens.get(at).map_or(0, |t| t.line);
        self.problems.push(format!("line {line}: {text}"));
    }

    /// A name, not a field, that is not a local: a global of its side.
    pub(super) fn free(&self, at: usize) -> bool {
        let token = &self.tokens[at];
        token.kind == TokenKind::Name
            && !KEYWORDS.contains(&token.text.as_str())
            && !(at > 0 && (self.tokens[at - 1].sym(".") || self.tokens[at - 1].sym(":")))
            && !self.local(at, &token.text)
    }

    pub(super) fn run(&mut self) {
        let mut brackets: Vec<&str> = Vec::new();
        for at in 0..self.tokens.len() {
            let token = self.tokens[at].clone();
            match (token.kind, token.text.as_str()) {
                (TokenKind::Sym, "(") => brackets.push("("),
                (TokenKind::Sym, "{") => brackets.push("{"),
                (TokenKind::Sym, "[") => brackets.push("["),
                (TokenKind::Sym, ")" | "}" | "]") => {
                    brackets.pop();
                }
                (TokenKind::Sym, "...") => self.problem(
                    at,
                    "`...` stands for code that is not there; every example is whole (10.1, rule 2)"
                        .into(),
                ),
                (TokenKind::Str, text) => self.string(at, text, None),
                (TokenKind::Name, _) => self.name(at, brackets.last().copied()),
                _ => {}
            }
        }
    }

    pub(super) fn name(&mut self, at: usize, bracket: Option<&str>) {
        let token = self.tokens[at].clone();
        let name = token.text.as_str();
        if KEYWORDS.contains(&name) || self.taken.contains(&at) {
            return;
        }
        let previous = at.checked_sub(1).map(|p| self.tokens[p].clone());
        let next = self.tokens.get(at + 1).cloned();
        if previous
            .as_ref()
            .is_some_and(|p| p.sym("::") || p.word("goto"))
            || next.as_ref().is_some_and(|n| n.sym("::"))
        {
            return;
        }
        if let Some(previous) = previous.as_ref().filter(|p| p.sym(".") || p.sym(":")) {
            self.field(at, previous.text == ":");
            return;
        }
        if OLD_NAMES.contains(&name) {
            self.problem(
                at,
                format!(
                    "`{name}` is a name of the API that was deleted; write the scripting API's own \
                     (section 2 of the spec maps each old name)"
                ),
            );
            return;
        }
        let key = bracket == Some("{")
            && next.as_ref().is_some_and(|n| n.sym("="))
            && previous
                .as_ref()
                .is_some_and(|p| p.sym("{") || p.sym(",") || p.sym(";"));
        if key {
            if let Some(kind) = name_kind(name, "string|integer", "") {
                self.field_value(at + 2, kind);
            }
            return;
        }
        if self.local(at, name) {
            return;
        }
        let side = self.side(at);
        if !side.globals.contains(name) {
            let hint = if self.ingame[at] && self.server_locals.contains(name) {
                " (a local of the server script cannot be used inside an in-game function: \
                 pass it as an argument of `Run`)"
                    .to_owned()
            } else if self.ingame[at] && self.index.server.globals.contains(name) {
                " (it is the server's: inside an in-game function only the names of section \
                 5.2 are there)"
                    .to_owned()
            } else if self.index.natives.all.contains_key(name)
                || self.index.natives.aliases.contains_key(name)
            {
                " (a native is called as `Native.<Domain>.NAME(...)` in an in-game function, or \
                 `player.Native.<Domain>.NAME(...)` on the server)"
                    .to_owned()
            } else {
                did_you_mean(closest(name, side.globals.iter().map(String::as_str)))
            };
            self.problem(
                at,
                format!(
                    "`{name}` is not a name scripts have {}; declare it with `local` if it is \
                     the example's own{hint}",
                    side.where_()
                ),
            );
            return;
        }
        if name == "Vector3" || name == "Vector4" {
            self.position(at);
        }
    }

    /// The value of a table field from `from`, up to its `,` or `}`: any string in it is a name
    /// of `kind`.
    pub(super) fn field_value(&mut self, from: usize, kind: Name) {
        let mut depth = 0usize;
        let mut at = from;
        while let Some(token) = self.tokens.get(at).cloned() {
            match (token.kind, token.text.as_str()) {
                (TokenKind::Sym, "(" | "{" | "[") => depth += 1,
                (TokenKind::Sym, ")" | "}" | "]") if depth == 0 => break,
                (TokenKind::Sym, ")" | "}" | "]") => depth -= 1,
                (TokenKind::Sym, "," | ";") if depth == 0 => break,
                (TokenKind::Str, text) => self.string(at, text, Some(kind)),
                _ => {}
            }
            at += 1;
        }
    }

    /// `.name` or `:name` at `at`.
    pub(super) fn field(&mut self, at: usize, method: bool) {
        let name = self.tokens[at].text.clone();
        let side = self.side(at);
        let class = at
            .checked_sub(2)
            .filter(|left| self.free(*left))
            .map(|left| self.tokens[left].text.clone())
            .filter(|left| side.classes.contains_key(left));
        if method {
            if let Some(class) = &class {
                if side.member(class, &name).is_some() {
                    self.problem(
                        at,
                        format!("`{class}:{name}` is called with a dot: `{class}.{name}(...)`"),
                    );
                }
                return;
            }
            if name.starts_with(|c: char| c.is_ascii_lowercase()) {
                if !STRING_METHODS.contains(&name.as_str()) {
                    self.problem(
                        at,
                        format!("`:{name}` is no method of the API or of Lua's strings"),
                    );
                }
                return;
            }
            match side.methods.get(&name).cloned() {
                Some(candidates) => self.strings_of_call(at + 1, &name, &candidates),
                None => {
                    let hint = if side.members.contains(&name) {
                        format!(" (`{name}` is not a method: read it with a dot)")
                    } else {
                        did_you_mean(closest(&name, side.methods.keys().map(String::as_str)))
                    };
                    self.problem(
                        at,
                        format!("no class has a method `{name}` {}{hint}", side.where_()),
                    );
                }
            }
            return;
        }
        if let Some(class) = class {
            if class == "Native" && name != "Out" {
                self.native_global(at);
                return;
            }
            match side.member(&class, &name) {
                Some(Some(params)) => {
                    let params = params.clone();
                    self.strings_of_call(at + 1, &format!("{class}.{name}"), &[params]);
                }
                Some(None) => {}
                None => {
                    let view = &side.classes[&class];
                    let names = view
                        .functions
                        .keys()
                        .chain(&view.properties)
                        .map(String::as_str);
                    let hint = if side.methods.contains_key(&name) {
                        format!(" (`{name}` is a method of its objects: `object:{name}(...)`)")
                    } else {
                        did_you_mean(closest(&name, names))
                    };
                    self.problem(
                        at,
                        format!("`{class}` has no `{name}` {}{hint}", side.where_()),
                    );
                }
            }
            return;
        }
        if name == "Native" {
            self.native_of_player(at);
            return;
        }
        // A library table's field: `string.format`, `math.floor`.
        if let Some(left) = at.checked_sub(2).filter(|left| self.free(*left)) {
            let root = self.tokens[left].text.clone();
            if let Some(fields) = side.library.get(&root)
                && !fields.contains(&name)
            {
                self.problem(
                    at,
                    format!(
                        "`{root}.{name}` is not in Lua's library here{}",
                        did_you_mean(closest(&name, fields.iter().map(String::as_str)))
                    ),
                );
            }
            return;
        }
        if name.starts_with(|c: char| c.is_ascii_uppercase())
            && !side.members.contains(&name)
            && !self.own.contains(&name)
        {
            self.problem(
                at,
                format!(
                    "no class has a property or function `{name}` {}{}",
                    side.where_(),
                    did_you_mean(closest(&name, side.members.iter().map(String::as_str)))
                ),
            );
        }
    }

    /// The strings given to the call whose `(` is at `open`, if one is: each is checked against
    /// what its parameter takes, in the first of `candidates` that says.
    pub(super) fn strings_of_call(&mut self, open: usize, member: &str, candidates: &[Vec<Param>]) {
        let Some(args) = call_args(&self.tokens, open) else {
            return;
        };
        for (index, (start, end)) in args.into_iter().enumerate() {
            if end != start + 1 || self.tokens[start].kind != TokenKind::Str {
                continue;
            }
            let kind = candidates.iter().find_map(|params| {
                params
                    .get(index)
                    .and_then(|p| name_kind(&p.name, &p.kind, member))
            });
            if let Some(kind) = kind {
                let text = self.tokens[start].text.clone();
                self.string(start, &text, Some(kind));
            }
        }
    }

    /// A string at `at`: a name rule 5 does not allow is a problem.
    pub(super) fn string(&mut self, at: usize, text: &str, kind: Option<Name>) {
        if self.given.contains(text) {
            return;
        }
        let upper = text.to_ascii_uppercase();
        let lower = text.to_ascii_lowercase();
        let allowed = |kind: Name| {
            kind.allowed()
                .iter()
                .any(|name| name.eq_ignore_ascii_case(text))
        };
        let found = match kind {
            Some(kind) if !allowed(kind) => Some(kind),
            Some(_) => None,
            None if upper.starts_with("WEAPON") && !allowed(Name::Weapon) => Some(Name::Weapon),
            None if WEATHER_NAMES.contains(&text) && !allowed(Name::Weather) => Some(Name::Weather),
            None if model_like(&lower) && !allowed(Name::Model) => Some(Name::Model),
            None if text.contains('@')
                && !text.contains("://")
                && !text.contains('.')
                && !text.contains(' ')
                && !allowed(Name::Dictionary) =>
            {
                Some(Name::Dictionary)
            }
            None => None,
        };
        if let Some(kind) = found {
            self.problem(
                at,
                format!(
                    "'{text}' is a {} rule 5 of the brief does not allow: use {}",
                    kind.word(),
                    kind.allowed()
                        .iter()
                        .map(|n| format!("'{n}'"))
                        .collect::<Vec<_>>()
                        .join(" or ")
                ),
            );
            return;
        }
        if text.contains("://") {
            let ok = text
                .strip_prefix("https://example.com")
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#', ':']));
            if !ok {
                self.problem(
                    at,
                    format!("'{text}': web addresses are https://example.com/... (10.1, rule 5)"),
                );
            }
        }
    }

    /// `Vector3(x, y, z)` at `at` with three numbers: a position farther than 30 m from the one
    /// rule 5 allows (and not a small offset) is a problem.
    pub(super) fn position(&mut self, at: usize) {
        let Some(args) = call_args(&self.tokens, at + 1) else {
            return;
        };
        let number = |(start, end): (usize, usize)| -> Option<f64> {
            let tokens = &self.tokens[start..end];
            match tokens {
                [n] if n.kind == TokenKind::Num => n.text.parse().ok(),
                [minus, n] if minus.sym("-") && n.kind == TokenKind::Num => {
                    n.text.parse::<f64>().ok().map(|v| -v)
                }
                _ => None,
            }
        };
        let values: Option<Vec<f64>> = args.iter().take(3).map(|a| number(*a)).collect();
        let Some(values) = values.filter(|v| v.len() == 3) else {
            return;
        };
        let length = values.iter().map(|v| v * v).sum::<f64>().sqrt();
        let distance = values
            .iter()
            .zip(PLACE)
            .map(|(v, p)| (v - p) * (v - p))
            .sum::<f64>()
            .sqrt();
        if length > POSITION_LENGTH && distance > NEAR {
            self.problem(
                at,
                format!(
                    "this position is {distance:.0} m from Vector3(-990.0, -2700.0, 20.0); rule 5 \
                     of the brief allows points within 30 m of it"
                ),
            );
        }
    }
}
