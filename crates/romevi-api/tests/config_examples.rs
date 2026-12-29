// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every TOML block of the guides is one the server takes: read with its own reader, so a page
//! never shows a key that is gone or a value of the wrong kind.
//!
//! A block's first line may be a comment that names its file: `# secrets.toml`, `# relay.toml`,
//! `# manifest.toml`, `# template.toml` or `# not server.toml` for TOML that is no file of a server.
//! Any other block is server.toml.
use romevi_script::manifest::Manifest;
use std::path::{Path, PathBuf};

/// The pages besides the site's that show the files.
const OTHER_PAGES: [&str; 6] = [
    "docs/HOSTING.md",
    "docs/PORTING.md",
    "docs/moderation.md",
    "README.md",
    "tools/skills/port-fivem-resource/SKILL.md",
    "tools/skills/romevi-resources/SKILL.md",
];
/// How a page writes a relay's secret, and one of its form.
const SECRET_SHOWN: &str = "romevi_rs_...";
const SECRET: &str = "romevi_rs_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

/// Every Markdown page below `folder`.
fn pages(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            pages(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            found.push(path);
        }
    }
}

/// The TOML blocks of a page, each with the line it starts at.
fn blocks(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut lines = text.lines().enumerate();
    while let Some((number, line)) = lines.next() {
        if line.trim() != "```toml" {
            continue;
        }
        let block = lines.by_ref().map(|(_, line)| line);
        let block = block.take_while(|line| line.trim() != "```");
        found.push((number + 1, block.collect::<Vec<_>>().join("\n")));
    }
    found
}

/// Why the program that reads the block's file would refuse it.
fn refused(block: &str) -> Option<String> {
    let text = block.replace(SECRET_SHOWN, SECRET);
    let named = text.trim_start().lines().next().unwrap_or_default();
    match named {
        "# not server.toml" => None,
        "# mods.toml" => romevi_server::mods::check::check_text(&text)
            .err()
            .map(|error| format!("{error:#}")),
        "# manifest.toml" => Manifest::parse(text.as_bytes())
            .err()
            .map(|error| error.to_string()),
        "# template.toml" => romevi_server::reference::check_template(&text).err(),
        "# relay.toml" => romevi_relay::RelaySettings::parse(&text)
            .err()
            .map(|error| error.to_string()),
        named => {
            let file = match named {
                "# secrets.toml" => "secrets.toml",
                _ => "server.toml",
            };
            romevi_server::reference::check_config(file, &text)
                .err()
                .map(|problems| problems.to_string())
        }
    }
}

#[test]
fn every_toml_block_of_the_guides_is_one_the_server_takes() {
    let root = romevi_api::root();
    let mut files: Vec<PathBuf> = OTHER_PAGES.iter().map(|page| root.join(page)).collect();
    pages(&root.join("docs/site"), &mut files);
    let mut checked = 0;
    let mut wrong = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("```cfg"), "{}", path.display());
        for (line, block) in blocks(&text) {
            checked += 1;
            if let Some(why) = refused(&block) {
                wrong.push(format!("{}:{line}: {why}", path.display()));
            }
        }
    }
    assert!(checked > 0, "no page shows TOML");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_other_starters_read_too() {
    let root = romevi_api::root();
    let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
    let relay =
        read("relay.example.toml").replace("secret = \"\"", &format!("secret = \"{SECRET}\""));
    romevi_relay::RelaySettings::parse(&relay).unwrap();
}
