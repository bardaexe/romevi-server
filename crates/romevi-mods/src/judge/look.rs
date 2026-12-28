// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What one file is: by its first bytes, then by its extension. The list says what is taken;
//! whatever is on no list counts as a program, because nobody looked into it.

use romevi_session::assets::header::{HEADER_LEN, check_resource, check_text, check_texture};
use romevi_session::assets::kind::{Extension, Layout, extension_of};
use romevi_session::assets::name::check_leaf;

/// The largest paper (a licence, a readme, a manifest) that is passed over.
const MAX_PAPER: usize = 4 << 20;
/// How far into a file the marks below are looked for.
const TAR_MARK_AT: usize = 257;
const ISO_MARK_AT: usize = 0x8001;

/// First bytes of what a computer runs.
const PROGRAMS: [(&[u8], &str); 15] = [
    (b"MZ", "a Windows program"),
    (b"\x7fELF", "a Linux program"),
    (b"\xfe\xed\xfa\xce", "a macOS program"),
    (b"\xfe\xed\xfa\xcf", "a macOS program"),
    (b"\xce\xfa\xed\xfe", "a macOS program"),
    (b"\xcf\xfa\xed\xfe", "a macOS program"),
    (b"\xca\xfe\xba\xbe", "a macOS or Java program"),
    (
        b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1",
        "an installer or an office file",
    ),
    (b"L\0\0\0\x01\x14\x02\0", "a shortcut"),
    (b"\0asm", "a WebAssembly program"),
    (b"#!", "a script"),
    (b"\x1bLua", "a compiled script"),
    (b"\x1bPluto", "a compiled script"),
    (b"DXBC", "a compiled shader"),
    (b"BC\xc0\xde", "compiled code"),
];
/// First bytes of movies, which hold scripts.
const MOVIES: [&[u8]; 5] = [b"GFX", b"C\x46X", b"FWS", b"CWS", b"ZWS"];
/// First bytes of archives that are not opened here.
const ARCHIVES: [&[u8]; 8] = [
    b"7z\xbc\xaf",
    b"Rar!",
    b"MSCF",
    b"\x1f\x8b",
    b"\xfd7zXZ",
    b"\x28\xb5\x2f\xfd",
    b"BZh",
    b"RPF",
];
const ZIP: &[u8] = b"PK\x03\x04";
/// Extensions of programs, scripts and shaders, whatever is inside.
const CODE: [&str; 44] = [
    "dll", "asi", "exe", "com", "scr", "sys", "cpl", "ocx", "msi", "msix", "appx", "jar", "bat",
    "cmd", "ps1", "psm1", "vbs", "vbe", "wsf", "wsh", "hta", "reg", "inf", "url", "lnk", "sh",
    "ahk", "lua", "luau", "luac", "js", "mjs", "cs", "csx", "py", "pyc", "fx", "hlsl", "cso",
    "addon64", "gfx", "swf", "so", "dylib",
];
/// Files a reader of the package wants and the game does not.
const PAPERS: [&str; 2] = ["md", "txt"];
const PAPER_NAMES: [&str; 8] = [
    "license",
    "licence",
    "readme",
    "credits",
    "copying",
    "notice",
    "changelog",
    "authors",
];
/// The manifests known here; another `.json` belongs to a program.
pub(super) const MANIFESTS: [&str; 2] = ["mod.json", "vicemod.json"];
const PICTURES: [(&str, &[u8]); 4] = [
    ("png", b"\x89PNG\r\n\x1a\n"),
    ("jpg", b"\xff\xd8\xff"),
    ("jpeg", b"\xff\xd8\xff"),
    ("webp", b"RIFF"),
];
const RESOURCE: &[u8] = b"RSC8";

/// What one file is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// A file of the game's that ROME VI gives to the game.
    Game,
    /// One it does not give to the game yet.
    NotYet(&'static str),
    /// A program, or something nobody looked into: what it is.
    Program(String),
    /// Another package.
    Zip,
    /// Passed over: it is never written to a player's PC.
    Paper,
    /// Broken or dishonest: why.
    Refused(String),
}

/// The lowercase extension of a path; empty without one.
fn extension(leaf: &str) -> String {
    leaf.rsplit_once('.')
        .map_or(String::new(), |(_, extension)| extension.to_lowercase())
}

fn marked(bytes: &[u8], at: usize, mark: &[u8]) -> bool {
    bytes.get(at..).is_some_and(|rest| rest.starts_with(mark))
}

/// What the file at `path` with these bytes is.
pub(super) fn look(path: &str, bytes: &[u8]) -> Look {
    let leaf = path.rsplit('/').next().unwrap_or(path);
    let extension = extension(leaf);
    if let Some((_, what)) = PROGRAMS.iter().find(|(mark, _)| bytes.starts_with(mark)) {
        return Look::Program((*what).to_owned());
    }
    if CODE.contains(&extension.as_str()) {
        return Look::Program(format!("a program or script (.{extension})"));
    }
    if MOVIES.iter().any(|mark| bytes.starts_with(mark)) {
        return Look::Program("a movie, which can hold scripts".to_owned());
    }
    if bytes.starts_with(ZIP) {
        return Look::Zip;
    }
    let archive = ARCHIVES.iter().any(|mark| bytes.starts_with(mark))
        || marked(bytes, TAR_MARK_AT, b"ustar")
        || marked(bytes, ISO_MARK_AT, b"CD001")
        || extension == "rpf";
    if archive {
        return Look::Program("an archive ROME VI does not look into".to_owned());
    }
    if let Some(known) = extension_of(leaf) {
        return game_file(leaf, known, bytes);
    }
    if bytes.starts_with(RESOURCE) {
        return Look::Program("a file of the game's format that may hold a script".to_owned());
    }
    if is_paper(leaf, &extension, bytes) {
        return Look::Paper;
    }
    Look::Program("a file ROME VI does not know".to_owned())
}

/// A file with the extension of one of the game's formats.
fn game_file(leaf: &str, known: &'static Extension, bytes: &[u8]) -> Look {
    if let Err(why) = check_leaf(leaf) {
        return Look::Refused(why.to_string());
    }
    let checked = match known.layout {
        Layout::Resource => {
            let header = &bytes[..bytes.len().min(HEADER_LEN)];
            check_resource(known.extension, header, bytes.len() as u64).map(|_| ())
        }
        Layout::Text => check_text(bytes).map(|_| ()),
        Layout::Dds => check_texture(bytes).map(|_| ()),
    };
    match checked {
        Err(why) => Look::Refused(why.to_string()),
        Ok(()) if known.registers => Look::Game,
        Ok(()) => Look::NotYet(known.extension),
    }
}

/// Whether the file is a paper or a picture that is one.
fn is_paper(leaf: &str, extension: &str, bytes: &[u8]) -> bool {
    if let Some((_, mark)) = PICTURES.iter().find(|(known, _)| *known == extension) {
        return bytes.starts_with(mark) && (extension != "webp" || marked(bytes, 8, b"WEBP"));
    }
    let lower = leaf.to_lowercase();
    let named = PAPERS.contains(&extension)
        || PAPER_NAMES.contains(&lower.as_str())
        || MANIFESTS.contains(&lower.as_str());
    named
        && bytes.len() <= MAX_PAPER
        && std::str::from_utf8(bytes).is_ok_and(|text| !text.contains('\0'))
}
