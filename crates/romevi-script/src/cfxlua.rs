//! CfxLua's additions to Lua, rewritten into standard Lua 5.4 before a legacy resource's
//! scripts are compiled (`legacy_client_scripts 'yes'`):
//!
//! - `` `adder` ``: the hash of a name, as a number.
//! - `a += b` and `-=`, `*=`, `/=`, `//=`, `%=`, `^=`, `&=`, `|=`, `<<=`, `>>=`, `..=`:
//!   `a = a + (b)`.
//! - `a?.b.c` and `a?[k]`: `nil` when `a` is `nil`, else `a.b.c`.
//!
//! The rewrite keeps every statement on its line, so an error still names the right one.
//! Strings and comments are never touched. A construct it cannot follow is left as it is, and
//! Lua's own syntax error says where.

use romevi_session::natives::joaat;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Name,
    Number,
    Text,
    Symbol,
    Backtick,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

const KEYWORDS: [&str; 22] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in",
    "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

const SYMBOLS: [&str; 24] = [
    "...", "..=", "<<=", ">>=", "//=", "..", "+=", "-=", "*=", "/=", "%=", "^=", "&=", "|=", "==",
    "~=", "<=", ">=", "<<", ">>", "//", "::", "?.", "?[",
];

/// The operator a compound assignment applies.
fn compound(symbol: &str) -> Option<&str> {
    match symbol {
        "+=" | "-=" | "*=" | "/=" | "%=" | "^=" | "&=" | "|=" => Some(&symbol[..1]),
        "<<=" | ">>=" | "//=" | "..=" => Some(&symbol[..2]),
        _ => None,
    }
}

/// `[[`, `[=[`…: how many `=` a long bracket at `at` has.
fn long_bracket(bytes: &[u8], at: usize) -> Option<usize> {
    if bytes.get(at) != Some(&b'[') {
        return None;
    }
    let level = bytes[at + 1..].iter().take_while(|b| **b == b'=').count();
    (bytes.get(at + 1 + level) == Some(&b'[')).then_some(level)
}

/// Where the long bracket of `level` opened at `at` ends (past its closing bracket).
fn long_end(bytes: &[u8], at: usize, level: usize) -> usize {
    let mut i = at + level + 2;
    while i < bytes.len() {
        if bytes[i] == b']'
            && bytes[i + 1..].iter().take_while(|b| **b == b'=').count() >= level
            && bytes.get(i + 1 + level) == Some(&b']')
        {
            return i + level + 2;
        }
        i += 1;
    }
    bytes.len()
}

/// The words of Lua source (CfxLua's included), comments and spaces left out.
pub(crate) fn tokens(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        let start = i;
        if byte.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"--") {
            i = match long_bracket(bytes, i + 2) {
                Some(level) => long_end(bytes, i + 2, level),
                None => bytes[i..]
                    .iter()
                    .position(|b| *b == b'\n')
                    .map_or(bytes.len(), |n| i + n),
            };
            continue;
        }
        let kind = if byte.is_ascii_alphabetic() || byte == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            Kind::Name
        } else if byte.is_ascii_digit()
            || (byte == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            // Digits, hex, fractions and exponents (with their sign). `3..x` is 3, then `..`.
            let hex = bytes[i..].starts_with(b"0x") || bytes[i..].starts_with(b"0X");
            i += 1;
            while i < bytes.len() {
                let exponent = match bytes[i - 1] {
                    b'e' | b'E' => !hex,
                    b'p' | b'P' => hex,
                    _ => false,
                };
                if bytes[i].is_ascii_alphanumeric()
                    || (bytes[i] == b'.' && bytes.get(i + 1) != Some(&b'.'))
                    || (matches!(bytes[i], b'+' | b'-') && exponent)
                {
                    i += 1;
                } else {
                    break;
                }
            }
            Kind::Number
        } else if byte == b'"' || byte == b'\'' {
            i += 1;
            while i < bytes.len() && bytes[i] != byte && bytes[i] != b'\n' {
                i += if bytes[i] == b'\\' { 2 } else { 1 };
            }
            i = i.min(bytes.len());
            if bytes.get(i) == Some(&byte) {
                i += 1;
            }
            Kind::Text
        } else if let Some(level) = long_bracket(bytes, i) {
            i = long_end(bytes, i, level);
            Kind::Text
        } else if byte == b'`' {
            i += 1;
            while i < bytes.len() && bytes[i] != b'`' && bytes[i] != b'\n' {
                i += 1;
            }
            if bytes.get(i) == Some(&b'`') {
                i += 1;
                Kind::Backtick
            } else {
                // Not closed on its line: not a hash. Lua will say so.
                Kind::Symbol
            }
        } else {
            i += SYMBOLS
                .iter()
                .find(|symbol| bytes[i..].starts_with(symbol.as_bytes()))
                .map_or_else(
                    // One character, whole even when it is not ASCII.
                    || source[i..].chars().next().map_or(1, char::len_utf8),
                    |symbol| symbol.len(),
                );
            Kind::Symbol
        };
        out.push(Token {
            kind,
            start,
            end: i.min(bytes.len()),
        });
    }
    out
}

struct Reader<'a> {
    source: &'a str,
    tokens: Vec<Token>,
}

impl<'a> Reader<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            tokens: tokens(source),
        }
    }

    fn text(&self, index: usize) -> &'a str {
        let token = self.tokens[index];
        &self.source[token.start..token.end]
    }

    fn is(&self, index: usize, symbol: &str) -> bool {
        self.tokens
            .get(index)
            .is_some_and(|token| token.kind == Kind::Symbol)
            && self.text(index) == symbol
    }

    fn keyword(&self, index: usize) -> bool {
        self.tokens[index].kind == Kind::Name && KEYWORDS.contains(&self.text(index))
    }

    fn name(&self, index: usize) -> bool {
        self.tokens
            .get(index)
            .is_some_and(|token| token.kind == Kind::Name)
            && !self.keyword(index)
    }

    /// The opening bracket that matches the closing one at `close`.
    fn opening(&self, close: usize) -> Option<usize> {
        let mut depth = 0usize;
        for index in (0..=close).rev() {
            if self.tokens[index].kind != Kind::Symbol {
                continue;
            }
            match self.text(index) {
                ")" | "]" | "}" => depth += 1,
                "(" | "[" | "{" | "?[" => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(index);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// The closing bracket that matches the opening one at `open`.
    fn closing(&self, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        for index in open..self.tokens.len() {
            if self.tokens[index].kind != Kind::Symbol {
                continue;
            }
            match self.text(index) {
                "(" | "[" | "{" | "?[" => depth += 1,
                ")" | "]" | "}" => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(index);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Where the variable or call that ends just before token `end` starts: `a`, `a.b[c]`,
    /// `f(x).y`, `(expr).z`.
    fn prefix_start(&self, end: usize) -> Option<usize> {
        let mut index = end.checked_sub(1)?;
        loop {
            let token = self.tokens[index];
            if token.kind == Kind::Symbol && matches!(self.text(index), ")" | "]" | "}") {
                let open = self.opening(index)?;
                let called = open.checked_sub(1).is_some_and(|before| {
                    self.name(before)
                        || self.tokens[before].kind == Kind::Text
                        || self.is(before, ")")
                        || self.is(before, "]")
                });
                if !called {
                    // A parenthesised expression starts here; anything else is not a prefix.
                    return (self.text(open) == "(").then_some(open);
                }
                index = open - 1;
            } else if token.kind == Kind::Text {
                // A call with a string: f"x".
                index = index.checked_sub(1)?;
                if !self.name(index) {
                    return None;
                }
            } else if self.name(index) {
                match index.checked_sub(1) {
                    Some(before) if self.is(before, ".") || self.is(before, ":") => {
                        index = before.checked_sub(1)?;
                    }
                    _ => return Some(index),
                }
            } else {
                return None;
            }
        }
    }

    /// The token after the chain of fields, indexes and calls that starts at `index`.
    fn chain_end(&self, mut index: usize) -> usize {
        loop {
            if (self.is(index, ".") || self.is(index, "?.") || self.is(index, ":"))
                && self.name(index + 1)
            {
                index += 2;
            } else if self.is(index, "[")
                || self.is(index, "?[")
                || self.is(index, "(")
                || self.is(index, "{")
            {
                match self.closing(index) {
                    Some(close) => index = close + 1,
                    None => return index,
                }
            } else if self
                .tokens
                .get(index)
                .is_some_and(|token| token.kind == Kind::Text)
            {
                index += 1;
            } else {
                return index;
            }
        }
    }

    /// The token after the expression that starts at `index`.
    fn expression_end(&self, start: usize) -> usize {
        let mut brackets = 0usize;
        let mut blocks = 0usize;
        // Whether the last token could end an operand: then a new operand starts a statement.
        let mut operand = false;
        let mut index = start;
        while index < self.tokens.len() {
            let token = self.tokens[index];
            let text = self.text(index);
            let nested = brackets > 0 || blocks > 0;
            match token.kind {
                Kind::Symbol => match text {
                    "(" | "[" | "{" | "?[" => {
                        brackets += 1;
                        operand = false;
                    }
                    ")" | "]" | "}" => {
                        if brackets == 0 {
                            return index;
                        }
                        brackets -= 1;
                        operand = true;
                    }
                    ";" | "," | "=" | "::" if !nested => return index,
                    "..." => operand = true,
                    _ if !nested && compound(text).is_some() => return index,
                    _ => operand = false,
                },
                Kind::Text => operand = true,
                Kind::Number | Kind::Backtick => {
                    if operand && !nested {
                        return index;
                    }
                    operand = true;
                }
                Kind::Name => match text {
                    "function" | "if" | "do" | "repeat" if nested || !operand => {
                        // A function value (or, inside one, its statements) opens a block.
                        if text == "function" || blocks > 0 {
                            blocks += 1;
                        }
                        operand = false;
                    }
                    "end" | "until" if blocks > 0 => {
                        blocks -= 1;
                        operand = text == "end";
                    }
                    "and" | "or" | "not" => operand = false,
                    "nil" | "true" | "false" => {
                        if operand && !nested {
                            return index;
                        }
                        operand = true;
                    }
                    _ if self.keyword(index) => {
                        if !nested {
                            return index;
                        }
                        operand = false;
                    }
                    _ => {
                        // A name after an operand starts the next statement, unless it is a
                        // field or a method of that operand.
                        let field = index.checked_sub(1).is_some_and(|b| {
                            self.is(b, ".") || self.is(b, ":") || self.is(b, "?.")
                        });
                        if operand && !nested && !field {
                            return index;
                        }
                        operand = true;
                    }
                },
            }
            index += 1;
        }
        index
    }
}

/// The most rewrites one script gets: more is a script nobody wrote by hand.
const REWRITES: usize = 20_000;

/// Rewrite CfxLua's additions in `source` into standard Lua. Standard Lua comes back as it was.
pub fn preprocess(source: &str) -> String {
    // Hashes: in place, in one pass.
    let mut text = String::with_capacity(source.len());
    let mut copied = 0;
    for token in tokens(source) {
        if token.kind == Kind::Backtick && token.end - token.start >= 2 {
            let name = &source[token.start + 1..token.end - 1];
            text.push_str(&source[copied..token.start]);
            text.push_str(&joaat(name).to_string());
            copied = token.end;
        }
    }
    text.push_str(&source[copied..]);

    for _ in 0..REWRITES {
        let reader = Reader::new(&text);
        // The last compound assignment first: what it contains is rewritten already.
        let assignment = (0..reader.tokens.len()).rev().find_map(|index| {
            if reader.tokens[index].kind != Kind::Symbol {
                return None;
            }
            let operator = compound(reader.text(index))?;
            let start = reader.prefix_start(index)?;
            let end = reader.expression_end(index + 1);
            (end > index + 1).then_some((start, index, end, operator))
        });
        if let Some((start, index, end, operator)) = assignment {
            let from = reader.tokens[start].start;
            let target = &text[from..reader.tokens[index - 1].end];
            let value = &text[reader.tokens[index + 1].start..reader.tokens[end - 1].end];
            let rewritten = format!("{target} = {target} {operator} ({value})");
            let until = reader.tokens[end - 1].end;
            text.replace_range(from..until, &rewritten);
            continue;
        }
        // The first safe navigation: the ones after it end up inside its function.
        let navigation = (0..reader.tokens.len()).find_map(|index| {
            if !(reader.is(index, "?.") || reader.is(index, "?[")) {
                return None;
            }
            let start = reader.prefix_start(index)?;
            let end = reader.chain_end(index);
            (end > index).then_some((start, index, end))
        });
        let Some((start, index, end)) = navigation else {
            return text;
        };
        let from = reader.tokens[start].start;
        let subject = &text[from..reader.tokens[index - 1].end];
        // `?.b` reads `.b`, `?[k]` reads `[k]`.
        let rest = &text[reader.tokens[index].start + 1..reader.tokens[end - 1].end];
        let rewritten = format!(
            "(function(__s) if __s == nil then return nil end return __s{rest} end)({subject})"
        );
        let until = reader.tokens[end - 1].end;
        text.replace_range(from..until, &rewritten);
    }
    text
}

// phase 6: delete with the old API (the rewriting goes with client scripts; the tokenizer's
// tests move with it to `lex.rs`)
#[cfg(test)]
mod tests {
    use super::*;

    /// Run `source` after the rewrite and return what it returns, as text.
    fn run(source: &str) -> String {
        let rewritten = preprocess(source);
        let lua = mlua::Lua::new();
        let values: mlua::MultiValue = lua
            .load(&rewritten)
            .eval()
            .unwrap_or_else(|error| panic!("{error}\n--- rewritten ---\n{rewritten}"));
        // As Lua itself prints them.
        let tostring: mlua::Function = lua.globals().get("tostring").unwrap();
        values
            .iter()
            .map(|value| tostring.call::<String>(value).unwrap())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn standard_lua_is_left_exactly_as_it_was() {
        for source in [
            "local a <const> = 1\nreturn a == 1 and a ~= 2, a <= 3, a >= 0, 7 // 2, 1 << 4, 'x' .. 'y'",
            "-- a += 1 in a comment `x` a?.b\nlocal s = 'a += 1 `x` a?.b' return s, [[`y` += ]]",
            "--[==[ long\n`x` += ?. ]==] return 1",
            "local t = {} t.x = t.x or 0 goto done ::done:: return ...",
            "return 0x10p2, 1e-3, 3..'x', 5 // 2",
        ] {
            assert_eq!(preprocess(source), source);
        }
    }

    #[test]
    fn backtick_hashes_become_numbers() {
        assert_eq!(run("return `adder`, `ADDER` == `adder`"), "3078201489 true");
        assert_eq!(
            run("local models = { [`adder`] = 'Adder' } return models[3078201489]"),
            "Adder"
        );
        // Not inside strings or comments.
        assert_eq!(run("return '`adder`' -- `x`"), "`adder`");
    }

    #[test]
    fn compound_assignments_apply_their_operator_to_the_whole_right_side() {
        assert_eq!(run("local a = 1 a += 2 return a"), "3");
        assert_eq!(run("local a = 10 a -= 2 + 3 return a"), "5");
        assert_eq!(run("local a = 2 a *= 3 + 1 a /= 2 return a"), "4.0");
        assert_eq!(
            run("local a, s = 7, 'x' a //= 2 a %= 2 s ..= 'y' .. 'z' return a, s"),
            "1 xyz"
        );
        assert_eq!(
            run("local a = 1 a <<= 4 a |= 1 a &= 0x13 a >>= 1 a ^= 2 return a"),
            "64.0"
        );
        // Fields, indexes, calls on the left; calls, tables and functions on the right.
        assert_eq!(
            run(r#"
                local t = { n = 1, list = { 5 }, get = function(self) return self end }
                local i = 1
                t.n += 1
                t.list[i] -= 2
                t:get().n *= 10
                t['n'] += (function() local x = 1 x += 1 return x end)()
                t.n += #t.list + select('#', 1, 2)
                t.n -= math.max(1,
                    2)
                local u = t.n u += 1 local v = u
                return t.n, t.list[1], v
            "#),
            "23 3 24"
        );
        // One statement after another on a line, with and without semicolons.
        assert_eq!(
            run("local a, b = 1, 1 a += 1 b += a; a += b if a > 0 then b += 1 end return a, b"),
            "5 4"
        );
        // Lines stay where they were.
        let rewritten = preprocess("local a = 1\na += 1\nerror('here')");
        assert_eq!(rewritten.lines().nth(2), Some("error('here')"));
    }

    #[test]
    fn safe_navigation_stops_at_nil() {
        assert_eq!(
            run(r#"
                local player = { job = { name = 'police', grade = { level = 3 } }, items = { 'a' } }
                local nobody
                return player?.job.name, nobody?.job.name, player?.job?.grade?.level,
                    player?.gang?.name, player?.items[1], nobody?['x'], player?['job'].name,
                    (nobody)?.x, player.job?.grade.level
            "#),
            "police nil 3 nil a nil police nil 3"
        );
        // Calls in the chain run only when there is something to call them on.
        assert_eq!(
            run(r#"
                local calls = 0
                local t = { f = function() calls = calls + 1 return { v = 9 } end }
                local n
                local a, b = t?.f().v, n?.f().v
                return a, b, calls
            "#),
            "9 nil 1"
        );
        // Together with the rest.
        assert_eq!(
            run(
                "local t = { n = 1 } t.n += t?.n + (t?.missing or `adder` - 3078201489) return t.n"
            ),
            "2"
        );
    }

    #[test]
    fn what_it_cannot_follow_is_left_for_lua_to_report() {
        let source = "local a = 1\n+= 2";
        assert_eq!(preprocess(source), source);
        assert!(mlua::Lua::new().load(preprocess(source)).exec().is_err());
        // Never loops, whatever it is given.
        for source in [
            "a +=",
            "?.",
            "a?.",
            "`",
            "x ?. ?. y += += 1",
            "a ..= ..= b",
            "((((",
            "]]",
        ] {
            let _ = preprocess(source);
        }
    }

    /// Every `.lua` under the folder `CFXLUA_CORPUS` names: standard Lua must come back
    /// unchanged, and what the rewrite touches must compile.
    /// `CFXLUA_CORPUS=<resources folder> cargo test -p romevi-script corpus -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a folder of scripts"]
    fn a_corpus_of_real_scripts_survives_the_rewrite() {
        let root = std::env::var_os("CFXLUA_CORPUS").expect("CFXLUA_CORPUS");
        let mut folders = vec![std::path::PathBuf::from(root)];
        let (mut files, mut plain, mut rewritten, mut fixed) = (0, 0, 0, 0);
        let mut broken = Vec::new();
        let lua = mlua::Lua::new();
        let compiles = |source: &str| lua.load(source).into_function().is_ok();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "lua")
                    && let Ok(source) = std::fs::read_to_string(&path)
                {
                    files += 1;
                    let before = compiles(&source);
                    let after = preprocess(&source);
                    if before {
                        plain += 1;
                        if after != source {
                            broken.push(format!("changed standard Lua: {}", path.display()));
                        }
                    } else if after != source {
                        rewritten += 1;
                        if compiles(&after) {
                            fixed += 1;
                        } else {
                            let error = lua.load(&after).into_function().unwrap_err();
                            broken.push(format!("{}: {error}", path.display()));
                        }
                    }
                }
            }
        }
        println!(
            "{files} scripts: {plain} standard Lua, {rewritten} rewritten ({fixed} now compile)"
        );
        for line in &broken {
            println!("  {line}");
        }
        assert!(
            !broken.iter().any(|line| line.starts_with("changed")),
            "standard Lua was changed"
        );
    }
}
