// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Types as LuaLS writes them: their names, and whether they parse.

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

pub(super) fn tokenize(text: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let character = chars[i];
        if character.is_whitespace() {
            i += 1;
        } else if character == '\'' || character == '"' {
            let end = chars[i + 1..]
                .iter()
                .position(|d| *d == character)
                .ok_or("a string is not closed")?;
            tokens.push(chars[i..i + end + 2].iter().collect());
            i += end + 2;
        } else if character.is_ascii_alphanumeric() || character == '_' || character == '.' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || "_.".contains(chars[i])) {
                i += 1;
            }
            tokens.push(chars[start..i].iter().collect());
        } else if character == '[' && chars.get(i + 1) == Some(&']') {
            tokens.push("[]".into());
            i += 2;
        } else if "|?(),:<>".contains(character) {
            tokens.push(character.to_string());
            i += 1;
        } else {
            return Err(format!("`{character}`"));
        }
    }
    Ok(tokens)
}

pub(super) struct TypeParser<'a> {
    pub(super) tokens: &'a [String],
    pub(super) at: usize,
    pub(super) names: Vec<String>,
}

impl TypeParser<'_> {
    pub(super) fn peek(&self) -> Option<&str> {
        self.tokens.get(self.at).map(String::as_str)
    }

    pub(super) fn expect(&mut self, token: &str) -> Result<(), String> {
        if self.peek() == Some(token) {
            self.at += 1;
            Ok(())
        } else {
            Err(format!("`{token}` expected"))
        }
    }

    pub(super) fn union(&mut self) -> Result<(), String> {
        self.postfix()?;
        while self.peek() == Some("|") {
            self.at += 1;
            self.postfix()?;
        }
        Ok(())
    }

    pub(super) fn postfix(&mut self) -> Result<(), String> {
        self.primary()?;
        while matches!(self.peek(), Some("[]" | "?")) {
            self.at += 1;
        }
        Ok(())
    }

    pub(super) fn primary(&mut self) -> Result<(), String> {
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
