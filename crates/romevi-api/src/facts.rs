// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the code says, read from the running code where it can be (the globals scripts get,
//! the console's commands, the settings' ranges and defaults, the manifest's keys) and from the
//! source where it cannot (the events the server raises, the lines server.cfg reads).
use romevi_script::surface::{self, ClassRecord, Global};
use romevi_server::surface as server;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub struct Facts {
    /// The classes the runtime's class helper recorded, by side (`server`, `ingame`).
    pub records: BTreeMap<&'static str, Vec<ClassRecord>>,
    pub server: Vec<Global>,
    pub ingame: Vec<Global>,
    pub base_server: Vec<Global>,
    pub base_game: Vec<Global>,
    pub commands: Vec<server::ConsoleCommand>,
    pub player_commands: Vec<&'static str>,
    pub restart: Vec<&'static str>,
    pub start_only: Vec<&'static str>,
    pub world: Vec<(&'static str, server::Takes)>,
    pub levels: Vec<(&'static str, &'static str)>,
    pub topics: Vec<(&'static str, &'static str)>,
    /// The keys a manifest may have.
    pub manifest_keys: Vec<&'static str>,
    pub default_aces: Vec<(String, String, bool)>,
    /// Event names the server and the runtime raise or hear.
    pub events: BTreeSet<String>,
    /// The first words server.cfg reads (`sv_maxclients`, `set`...).
    pub directives: BTreeSet<String>,
    /// The names `set` treats as the server's own (besides the shared world's).
    pub settings: BTreeSet<String>,
    /// The natives table's header: the game build.
    pub game_build: String,
}

impl Facts {
    pub fn read(root: &Path) -> anyhow::Result<Self> {
        let lua = |result: romevi_script::mlua::Result<Vec<Global>>| {
            result.map_err(|e| anyhow::anyhow!("{e}"))
        };
        let config = source(&root.join("crates/romevi-server/src/config/reader.rs"))?;
        let values = source(&root.join("crates/romevi-server/src/config/values.rs"))?;
        let natives = std::fs::read_to_string(root.join("crates/romevi-session/data/natives.tsv"))?;
        let game_build = natives
            .lines()
            .find_map(|line| line.strip_prefix("# Game build "))
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap_or_default()
            .to_owned();
        let (server, classes) = server::script_surface()?;
        Ok(Self {
            records: BTreeMap::from([
                ("server", classes),
                (
                    "ingame",
                    surface::in_game_records().map_err(|e| anyhow::anyhow!("{e}"))?,
                ),
            ]),
            server,
            ingame: lua(surface::in_game())?,
            base_server: lua(surface::baseline_server())?,
            base_game: lua(surface::baseline_game())?,
            commands: server::console_commands(),
            player_commands: server::player_commands(),
            restart: server::restart_settings(),
            start_only: server::start_only(),
            world: server::world_settings(),
            levels: server::log_levels(),
            topics: server::log_topics(),
            manifest_keys: romevi_script::manifest::KEYS.to_vec(),
            default_aces: server::default_aces(),
            events: event_names(root)?,
            directives: match_arms(&config, "fn directive(")?,
            settings: match_arms(&values, "fn setting(")?,
            game_build,
        })
    }

    /// The globals of `side` (`server`, `ingame`), and Lua's own that it keeps.
    pub fn side(&self, side: &str) -> (&[Global], &[Global]) {
        match side {
            "server" => (&self.server, &self.base_server),
            _ => (&self.ingame, &self.base_game),
        }
    }
}

/// A source file, with `\n` line ends whatever the checkout has.
fn source(path: &Path) -> anyhow::Result<String> {
    Ok(std::fs::read_to_string(path)?.replace("\r\n", "\n"))
}

/// A file's code without its test module: the first `#[cfg(test)] mod name {` (a test module
/// in a file of its own, `mod tests;`, leaves the code after it).
fn without_tests(text: &str) -> &str {
    let marker = "#[cfg(test)]\nmod ";
    text.match_indices(marker)
        .find(|(at, _)| {
            let rest = &text[at + marker.len()..];
            rest.lines()
                .next()
                .is_some_and(|line| line.trim_end().ends_with('{'))
        })
        .map_or(text, |(at, _)| &text[..at])
}

/// The string literals of `text`, in order.
fn literals(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else { break };
        found.push(&after[..end]);
        rest = &after[end + 1..];
    }
    found
}

/// The names of events in the server's and the runtime's code: `"romevi:..."` literals, and
/// the plain ones they raise by name (`Event::new("name", ...)`, `name: "name".into()`).
fn event_names(root: &Path) -> anyhow::Result<BTreeSet<String>> {
    let mut files = Vec::new();
    for dir in ["crates/romevi-server/src", "crates/romevi-script/src"] {
        crate::docs::find(&root.join(dir), ".rs", &mut files)?;
    }
    let mut names = BTreeSet::new();
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if name == "tests.rs" || name.ends_with("_tests.rs") {
            continue;
        }
        let text = source(&file)?;
        let code = without_tests(&text);
        for literal in literals(code) {
            if let Some(rest) = literal.strip_prefix("romevi:")
                && !rest.is_empty()
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+-_".contains(&b))
            {
                names.insert(literal.to_owned());
            }
        }
        for marker in ["Event::new(\"", "name: \""] {
            for (at, _) in code.match_indices(marker) {
                let after = &code[at + marker.len()..];
                if let Some(end) = after.find('"') {
                    let name = &after[..end];
                    let raised =
                        after[end..].starts_with("\".into()") || marker.starts_with("Event");
                    if raised
                        && !name.is_empty()
                        && name.bytes().all(|b| b.is_ascii_alphanumeric())
                        && name.as_bytes()[0].is_ascii_lowercase()
                    {
                        names.insert(name.to_owned());
                    }
                }
            }
        }
    }
    Ok(names)
}

/// The string patterns of a `match` in the function that starts at `start` (rustfmt's layout:
/// `"a" | "b" => ...`, or one pattern a line ending in `|`).
fn match_arms(text: &str, start: &str) -> anyhow::Result<BTreeSet<String>> {
    let at = text
        .find(start)
        .ok_or_else(|| anyhow::anyhow!("`{start}` is not in the code any more"))?;
    let body = without_tests(&text[at..]);
    // The function ends at the first line that closes at its own indentation.
    let end = body.find("\n    }\n").unwrap_or(body.len());
    let mut names = BTreeSet::new();
    for line in body[..end].lines() {
        let line = line.trim();
        if !(line.starts_with('"') || line.starts_with("| \"")) {
            continue;
        }
        let pattern = match line.split_once("=>") {
            Some((pattern, _)) => pattern,
            None if line.ends_with('|') || line.starts_with('|') || line.ends_with('"') => line,
            None => continue,
        };
        // `"license_key" if value.is_empty()`: the guard is not a name.
        let pattern = pattern.split(" if ").next().unwrap_or(pattern);
        for literal in literals(pattern) {
            if !literal.is_empty()
                && literal
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            {
                names.insert(literal.to_owned());
            }
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    #[test]
    fn match_arms_are_read_as_rustfmt_writes_them() {
        let code = r#"
    fn directive(&mut self) {
        match command.as_str() {
            "exec" => {
                bail!("nope")
            }
            "ensure" | "start" => {}
            "license_key" if value.is_empty() => self.x = None,
            "a"
            | "b" => {}
            "c"
            | "d" => {}
            "sets" => moved_to_portal("sets"),
            _ => bail!("unsupported"),
        }
    }
    fn other() { "zzz" => }
"#;
        let names = super::match_arms(code, "fn directive(").unwrap();
        assert_eq!(
            names.into_iter().collect::<Vec<_>>(),
            [
                "a",
                "b",
                "c",
                "d",
                "ensure",
                "exec",
                "license_key",
                "sets",
                "start"
            ]
        );
    }
}
