// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Tests listen on the loopback only. Windows asks for firewall permission the first time a new
//! program listens on any other address, and every build makes new test programs (each with a
//! hash in its name, in a target folder of its own), so a test that binds every address
//! (`0.0.0.0`, `[::]`) asks again after every build. The loopback is never asked about.
//!
//! This reads every Rust file of the workspace's crates:
//! - test code (a `tests` or `benches` folder, a `*tests.rs` file, a `#[cfg(test)]` module)
//!   binds no address that means every address;
//! - shipped code names one only in the files of [`SHIPPED`], whose sockets take the address
//!   from their caller or follow their peer, so that tests can give them the loopback.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

/// The workspace's crates.
const CRATES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

/// Shipped files that bind every address, and how many times each names one. Every one of them
/// binds there only for the real server, launcher or router, and on the loopback when its
/// caller or its peer is on this PC.
const SHIPPED: [(&str, usize); 4] = [
    // Binds nothing: the first address of a block no page may reach.
    ("romevi-nui/src/guard/public.rs", 1),
    // A client toward a server elsewhere (the loopback for one on this PC).
    ("romevi-quic/src/endpoint/address.rs", 2),
    // The home network's answers, the tests' on the loopback.
    ("romevi-server/src/net/lan.rs", 1),
    // The router's search and this PC's address toward it (the loopback for the tests' router).
    ("romevi-server/src/net/upnp/mod.rs", 1),
];

/// Code that names every address, compared without spaces.
const WILDCARD_CODE: [&str; 5] = [
    "Ipv4Addr::UNSPECIFIED",
    "Ipv6Addr::UNSPECIFIED",
    "Ipv4Addr::new(0,0,0,0)",
    "Ipv6Addr::new(0,0,0,0,0,0,0,0)",
    "([0,0,0,0],",
];

/// Words on a line (or the one before) that show a string address is bound to, not read as
/// configuration text.
const BINDING: [&str; 5] = ["bind", "listen:", "Endpoint::", "UdpSocket", "TcpListener"];

/// A Rust file as this check reads it: its code without comments and with string literals
/// emptied (one entry per source line), and its string literals by the line each starts on.
#[derive(Default)]
struct Source {
    code: Vec<String>,
    strings: Vec<(usize, String)>,
}

impl Source {
    fn read(text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let mut code = String::new();
        let mut strings = Vec::new();
        let (mut at, mut line, mut counted) = (0, 0, 0);
        while at < chars.len() {
            line += code[counted..].matches('\n').count();
            counted = code.len();
            at = match (chars[at], chars.get(at + 1).copied()) {
                ('/', Some('/')) => skip_to_line_end(&chars, at),
                ('/', Some('*')) => skip_block_comment(&chars, at, &mut code),
                ('\'', _) => skip_char_literal(&chars, at, &mut code),
                ('"', _) => read_string(&chars, at, 0, line, &mut code, &mut strings),
                ('r', Some('"' | '#')) if raw_string_starts(&chars, at) => {
                    let hashes = chars[at + 1..].iter().take_while(|c| **c == '#').count();
                    read_string(
                        &chars,
                        at + 1 + hashes,
                        hashes,
                        line,
                        &mut code,
                        &mut strings,
                    )
                }
                (other, _) => {
                    code.push(other);
                    at + 1
                }
            };
        }
        let code = code.split('\n').map(str::to_owned).collect();
        Self { code, strings }
    }
}

fn skip_to_line_end(chars: &[char], mut at: usize) -> usize {
    while at < chars.len() && chars[at] != '\n' {
        at += 1;
    }
    at
}

/// Skips a block comment, keeping its line breaks so lines still count right.
fn skip_block_comment(chars: &[char], mut at: usize, code: &mut String) -> usize {
    at += 2;
    while at < chars.len() && !(chars[at] == '*' && chars.get(at + 1) == Some(&'/')) {
        if chars[at] == '\n' {
            code.push('\n');
        }
        at += 1;
    }
    at + 2
}

/// Skips a character literal (`'"'`, `'\n'`); a lifetime's quote is kept as code.
fn skip_char_literal(chars: &[char], at: usize, code: &mut String) -> usize {
    if chars.get(at + 1) == Some(&'\\') {
        let close = chars[at + 2..].iter().position(|c| *c == '\'');
        return close.map_or(chars.len(), |close| at + 3 + close);
    }
    if chars.get(at + 2) == Some(&'\'') {
        return at + 3;
    }
    code.push('\'');
    at + 1
}

/// Whether the `r` at `at` starts a raw string (`r"`, `r#"`), not a name ending in `r`.
fn raw_string_starts(chars: &[char], at: usize) -> bool {
    let after_name = at > 0 && (chars[at - 1].is_alphanumeric() || chars[at - 1] == '_');
    let quote = chars[at + 1..].iter().find(|c| **c != '#');
    !after_name && quote == Some(&'"')
}

/// Reads the string whose opening quote is at `at` (closed by a quote and `hashes` `#`s),
/// leaves `""` and its line breaks in the code, and returns where the code goes on.
fn read_string(
    chars: &[char],
    at: usize,
    hashes: usize,
    line: usize,
    code: &mut String,
    strings: &mut Vec<(usize, String)>,
) -> usize {
    let mut end = at + 1;
    let mut text = String::new();
    while end < chars.len() {
        if hashes == 0 && chars[end] == '\\' {
            text.extend(chars[end..].iter().take(2));
            end += 2;
            continue;
        }
        if chars[end] == '"' && (1..=hashes).all(|step| chars.get(end + step) == Some(&'#')) {
            break;
        }
        text.push(chars[end]);
        end += 1;
    }
    code.push_str("\"\"");
    code.extend(text.chars().filter(|c| *c == '\n'));
    strings.push((line, text));
    end + 1 + hashes
}

/// Whether a whole file is test code by its path.
fn test_file(path: &Path) -> bool {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let in_test_folder = path
        .components()
        .any(|part| matches!(part.as_os_str().to_str(), Some("tests" | "benches")));
    in_test_folder || stem.ends_with("tests") || stem.ends_with("_test")
}

/// Whether a line opens test-only code (`#[cfg(test)]`, `#[cfg(all(test, ...))]`).
fn opens_test(line: &str) -> bool {
    let compact: String = line.split_whitespace().collect();
    compact.starts_with("#[cfg(test)]") || compact.starts_with("#[cfg(all(test")
}

/// The lines of `source` inside its `#[cfg(test)]` modules, and the files of the test
/// modules it declares (`mod tests;`, with or without `#[path]`).
fn test_parts(path: &Path, source: &Source) -> (BTreeSet<usize>, Vec<PathBuf>) {
    let (mut lines, mut files) = (BTreeSet::new(), Vec::new());
    let mut open = None;
    for (number, line) in source.code.iter().enumerate() {
        let trimmed = line.trim();
        if opens_test(trimmed) {
            open = Some(number);
            continue;
        }
        let Some(start) = open else { continue };
        if trimmed.starts_with("#[") || trimmed.is_empty() {
            continue;
        }
        open = None;
        let Some(name) = module_name(trimmed) else {
            continue;
        };
        if trimmed.ends_with(';') {
            files.push(module_file(path, source, start..number, name));
        } else {
            lines.extend(start..=closing_line(&source.code, number));
        }
    }
    (lines, files)
}

/// The name a module declaration (`mod tests {`, `pub(crate) mod tests;`) gives.
fn module_name(line: &str) -> Option<&str> {
    let after = line.split_once("mod ")?.1;
    let name = after
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .next()?;
    let declared = line.split_once("mod ")?.0.trim();
    (declared.is_empty() || declared.starts_with("pub")).then_some(name)
}

/// The file of module `name` declared in `path`, its `#[path]` (on `attributes`) first.
fn module_file(
    path: &Path,
    source: &Source,
    attributes: std::ops::Range<usize>,
    name: &str,
) -> PathBuf {
    let folder = path.parent().unwrap_or(Path::new(""));
    let given = attributes
        .filter(|line| source.code[*line].contains("#[path"))
        .find_map(|line| source.strings.iter().find(|(at, _)| *at == line));
    if let Some((_, given)) = given {
        return folder.join(given);
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let folder = match stem {
        "mod" | "lib" | "main" => folder.to_path_buf(),
        _ => folder.join(stem),
    };
    let file = folder.join(format!("{name}.rs"));
    if file.exists() {
        file
    } else {
        folder.join(name).join("mod.rs")
    }
}

/// The line of the brace closing the first one opened on line `from`.
fn closing_line(code: &[String], from: usize) -> usize {
    let mut depth = 0i32;
    for (number, line) in code.iter().enumerate().skip(from) {
        for c in line.chars() {
            depth += match c {
                '{' => 1,
                '}' => -1,
                _ => 0,
            };
            if depth == 0 && c == '}' {
                return number;
            }
        }
    }
    code.len().saturating_sub(1)
}

/// The lines of `source` that bind every address, among `lines`.
fn wildcard_lines(source: &Source, lines: impl Fn(usize) -> bool) -> Vec<usize> {
    let compact = |line: &str| line.split_whitespace().collect::<String>();
    let binding = |number: usize| {
        let near = number.saturating_sub(1)..=number;
        near.filter_map(|at| source.code.get(at))
            .any(|line| BINDING.iter().any(|word| compact(line).contains(word)))
    };
    let mut found: Vec<usize> = (0..source.code.len())
        .filter(|number| lines(*number))
        .filter(|number| {
            let line = compact(&source.code[*number]);
            WILDCARD_CODE.iter().any(|named| line.contains(named))
        })
        .collect();
    found.extend(
        source
            .strings
            .iter()
            .filter(|(number, text)| lines(*number) && wildcard_text(text))
            .filter(|(number, text)| text.ends_with(":0") || binding(*number))
            .map(|(number, _)| *number),
    );
    found.sort_unstable();
    found
}

/// Whether string text names every address.
fn wildcard_text(text: &str) -> bool {
    text.contains("0.0.0.0") || text.contains("[::]") || text == "::"
}

/// Every Rust file under `folder`, build output left out.
fn rust_files(folder: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.file_name().is_some_and(|name| name != "target") {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

#[test]
fn tests_bind_the_loopback_only() {
    let root = Path::new(CRATES).canonicalize().expect("the crates folder");
    let mut paths = Vec::new();
    rust_files(&root, &mut paths);
    let sources: BTreeMap<PathBuf, Source> = paths
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("a source file");
            (path, Source::read(&text))
        })
        .collect();
    let mut test_files = BTreeSet::new();
    let mut test_lines = BTreeMap::new();
    for (path, source) in &sources {
        let (lines, files) = test_parts(path, source);
        test_lines.insert(path.clone(), lines);
        test_files.extend(
            files
                .into_iter()
                .filter_map(|file| file.canonicalize().ok()),
        );
    }
    let mut problems = Vec::new();
    let mut shipped = BTreeMap::new();
    for (path, source) in &sources {
        let relative = path.strip_prefix(&root).unwrap_or(path);
        let name = relative.to_string_lossy().replace('\\', "/");
        let whole = test_file(relative) || test_files.contains(path);
        let tests = &test_lines[path];
        let in_test = |line: usize| whole || tests.contains(&line);
        for line in wildcard_lines(source, in_test) {
            problems.push(format!("{name}:{}: a test binds every address", line + 1));
        }
        let count = wildcard_lines(source, |line| !in_test(line)).len();
        if count > 0 {
            shipped.insert(name, count);
        }
    }
    let expected: BTreeMap<String, usize> = SHIPPED
        .iter()
        .map(|(name, count)| ((*name).to_owned(), *count))
        .collect();
    if shipped != expected {
        problems.push(format!(
            "shipped code binds every address in {shipped:?}, SHIPPED lists {expected:?}: a socket a test may reach takes its address from its caller or follows its peer (the loopback for one on this PC)"
        ));
    }
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n"));
}

#[test]
fn a_bound_wildcard_is_found_and_configuration_text_is_not() {
    let source = Source::read(concat!(
        "fn t() {\n",
        "    let a = UdpSocket::bind(\"0.0.0.0:46060\");\n",
        "    let b = \"[::]:0\"; // \"0.0.0.0:0\" in a comment\n",
        "    read(\"listen = 0.0.0.0:46060\");\n",
        "    let c = (Ipv4Addr::UNSPECIFIED, 0);\n",
        "    let d = '\"'; let e = r#\"0.0.0.0:0\"#;\n",
        "}\n",
    ));
    assert_eq!(wildcard_lines(&source, |_| true), vec![1, 2, 4, 5]);
    assert!(wildcard_lines(&source, |line| line == 3).is_empty());
}
