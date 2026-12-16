// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One example's natives: called by name in their domain, with their arguments.

use super::*;

impl<'a, 'r> Check<'a, 'r> {
    /// `Native.<Domain>.<NAME>(...)` at the domain's `at`: in an in-game function only.
    pub(super) fn native_global(&mut self, at: usize) {
        let domain = self.tokens[at].text.clone();
        let named = self.tokens.get(at + 1).is_some_and(|t| t.sym("."))
            && self
                .tokens
                .get(at + 2)
                .is_some_and(|t| t.kind == TokenKind::Name);
        if !self.ingame[at] {
            let name = if named {
                self.tokens[at + 2].text.clone()
            } else {
                "NAME".into()
            };
            self.problem(
                at,
                format!(
                    "natives run in a player's game: on the server use \
                     `player.Native.{domain}.{name}(...)`, or call it inside an in-game function"
                ),
            );
            if named {
                self.taken.insert(at + 2);
            }
            return;
        }
        if named {
            self.taken.insert(at + 2);
            self.native_call(at, &domain, at + 2);
        } else {
            self.domain(at, &domain);
        }
    }

    /// `x.Native[.Await].<Domain>.<NAME>(...)` at `Native`'s `at`: on the server only.
    pub(super) fn native_of_player(&mut self, at: usize) {
        if self.ingame[at] {
            self.problem(
                at,
                "inside an in-game function a native is called as `Native.<Domain>.NAME(...)`"
                    .into(),
            );
            return;
        }
        let mut j = at + 1;
        let field = |j: usize| {
            self.tokens.get(j).is_some_and(|t| t.sym("."))
                && self
                    .tokens
                    .get(j + 1)
                    .is_some_and(|t| t.kind == TokenKind::Name)
        };
        if field(j) && self.tokens[j + 1].text == "Await" {
            self.taken.insert(j + 1);
            j += 2;
        }
        if !field(j) {
            return;
        }
        let domain = self.tokens[j + 1].text.clone();
        self.taken.insert(j + 1);
        if !field(j + 2) {
            self.domain(j + 1, &domain);
            return;
        }
        self.taken.insert(j + 3);
        self.native_call(j + 1, &domain, j + 3);
    }

    /// Whether `domain` is one; a problem when not.
    pub(super) fn domain(&mut self, at: usize, domain: &str) -> bool {
        if self.index.natives.domains.contains_key(domain) {
            return true;
        }
        let hint = did_you_mean(closest(domain, self.index.natives.domains.keys().copied()));
        self.problem(at, format!("there is no native domain `{domain}`{hint}"));
        false
    }

    /// The native `name` of `domain` (its name's token at `at`), and its call's arguments.
    pub(super) fn native_call(&mut self, domain_at: usize, domain: &str, at: usize) {
        if !self.domain(domain_at, domain) {
            return;
        }
        let name = self.tokens[at].text.clone();
        let natives = self.index.natives.domains[domain].clone();
        let Some(native) = natives.get(name.as_str()).copied() else {
            let text = if let Some(other) = self.index.natives.all.get(name.as_str()) {
                if other.refused.is_some() {
                    format!(
                        "`{name}` cannot be called (it is refused: {})",
                        other.refused.as_deref().unwrap_or_default()
                    )
                } else {
                    format!(
                        "`{name}` is in `Native.{}`, not `Native.{domain}`",
                        other.domain
                    )
                }
            } else if let Some(other) = self.index.natives.aliases.get(name.as_str()) {
                format!(
                    "`{name}` is an older name of `{}` (in `Native.{}`): only a native's current \
                     name can be called",
                    other.name, other.domain
                )
            } else {
                format!(
                    "`Native.{domain}` has no `{name}`{}",
                    did_you_mean(closest(&name, natives.keys().copied()))
                )
            };
            self.problem(at, text);
            return;
        };
        let Some(args) = call_args(&self.tokens, at + 1) else {
            return;
        };
        let wanted = native.params.len();
        let vectors = native.params.iter().filter(|p| p.kind == "Vector3").count();
        let given = args.len();
        let fits = given >= wanted && (given - wanted) % 2 == 0 && (given - wanted) / 2 <= vectors;
        if !fits {
            let names: Vec<&str> = native.params.iter().map(|p| p.name.as_str()).collect();
            self.problem(
                at,
                format!(
                    "`Native.{domain}.{name}` takes {wanted} argument{} ({}), not {given}",
                    if wanted == 1 { "" } else { "s" },
                    if names.is_empty() {
                        "none".to_owned()
                    } else {
                        names.join(", ")
                    }
                ),
            );
            return;
        }
        if given != wanted {
            return;
        }
        for (param, (start, end)) in native.params.iter().zip(args) {
            if end == start + 1 && self.tokens[start].kind == TokenKind::Str {
                let kind = name_kind(&param.name, &param.kind, &name);
                let text = self.tokens[start].text.clone();
                self.string(start, &text, kind);
            }
        }
    }
}
