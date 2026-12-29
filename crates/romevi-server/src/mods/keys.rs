// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The keys of a mod in `mods.toml`: what each takes and is for. The reader goes by this list, and
//! so do the editors' schema and the words that help with a mistake.

/// What a key takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    Text,
    /// One of these words.
    Word(&'static [&'static str]),
    /// `true` or `false`.
    Yes,
    /// Texts in `[ ]`, or one alone.
    Texts,
}

/// One key.
#[derive(Clone, Copy, Debug)]
pub struct ModKey {
    pub name: &'static str,
    pub takes: Takes,
    pub example: &'static str,
    pub help: &'static str,
}

/// The table every mod has one of: `[mod.<id>]`.
pub const TABLE: &str = "mod";
/// The most characters of a text.
pub const MAX_TEXT: usize = 300;
/// The words of `deliver`; the first one is what `second` takes too, for the server itself.
pub const DELIVER: [&str; 2] = [SERVER, "source"];
pub(crate) const SERVER: &str = "server";

/// Every key, the ones used most first.
pub const KEYS: [ModKey; 9] = [
    ModKey {
        name: "source",
        takes: Takes::Text,
        example: "source = \"github:someone/benches\"",
        help: "Where the mod is published: github:owner/name, gitlab:, codeberg:, portwatch:id, vipermods:id, vicemods:owner/name, or the address of its page there. Left out for a file of your own (path).",
    },
    ModKey {
        name: "version",
        takes: Takes::Text,
        example: "version = \"1.4.0\"",
        help: "Exactly this version. Without it the newest one at the first start, and that one stays until you write another.",
    },
    ModKey {
        name: "file",
        takes: Takes::Text,
        example: "file = \"benches-{version}.zip\"",
        help: "Which file of a release, when it has several; {version} stands for its version.",
    },
    ModKey {
        name: "path",
        takes: Takes::Text,
        example: "path = \"my-mods/our-signs.zip\"",
        help: "A file in the server's folder: a mod of your own, or, beside source, your copy of that mod's file.",
    },
    ModKey {
        name: "permission",
        takes: Takes::Yes,
        example: "permission = true",
        help: "You made the mod, or its creator allowed you to hand it on. A file of your own needs it; so does a mod whose licence does not let your server hand it out.",
    },
    ModKey {
        name: "deliver",
        takes: Takes::Word(&DELIVER),
        example: "deliver = \"source\"",
        help: "Who hands the mod to players: \"server\", this server, or \"source\", the place where it is published. Without it this server does where the licence or permission lets it, else the source.",
    },
    ModKey {
        name: "second",
        takes: Takes::Text,
        example: "second = \"server\"",
        help: "Where players get it when the first way fails: an https address on GitHub, GitLab, Codeberg or ViperMods, or \"server\".",
    },
    ModKey {
        name: "entry",
        takes: Takes::Texts,
        example: "entry = [\"menu.asi\"]",
        help: "The .dll and .asi files of a program that are loaded. Without it every .asi, else its only .dll.",
    },
    ModKey {
        name: "without",
        takes: Takes::Texts,
        example: "without = [\"core\"]",
        help: "Mods it asks for that this server does without.",
    },
];

/// The key called `name`.
pub(crate) fn key(name: &str) -> Option<&'static ModKey> {
    KEYS.iter().find(|key| key.name == name)
}
