// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What Windows shows as the DLL's details, written as the compiled resource (`.res`) the linker takes,
//! so no resource compiler is needed. And a DLL that is the same, byte for byte, each time the same
//! source is built the same way.

use std::path::Path;

const TEXTS: [(&str, &str); 5] = [
    ("CompanyName", "ROME VI"),
    ("InternalName", "romevi"),
    (
        "LegalCopyright",
        "GPL-3.0-or-later. Source: https://portal.romevi.net/licenses",
    ),
    ("OriginalFilename", "romevi.dll"),
    ("ProductName", "ROME VI"),
];
/// The DLL's description, with the updater and without it.
const INSTALLS: &str = "ROME VI as a mod: installs ROME VI and starts it in the game";
const PACKED: &str = "ROME VI as a mod: starts the ROME VI it was packed with";
/// English (United States), and the code page of UTF-16.
const LANGUAGE: u16 = 0x0409;
const UTF16: u16 = 1200;
/// VS_FIXEDFILEINFO: its mark, its version, which flags count, VOS_NT_WINDOWS32 and VFT_DLL.
const FIXED_MARK: u32 = 0xFEEF_04BD;
const FIXED_VERSION: u32 = 0x0001_0000;
const FIXED_FLAGS: u32 = 0x3F;
const FOR_WINDOWS: u32 = 0x0004_0004;
const A_DLL: u32 = 2;
/// RT_VERSION, and the resource's flags (MOVEABLE | PURE).
const VERSION_TYPE: u16 = 16;
const FLAGS: u16 = 0x30;
/// Everything in a resource begins at a multiple of this.
const ALIGNED: usize = 4;
/// The bytes of a `.res` entry's header whose type and name are numbers.
const ENTRY_HEADER: u32 = 32;
/// Before a type or a name that is a number.
const A_NUMBER: u16 = 0xFFFF;

fn wide(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().chain([0]);
    units.flat_map(u16::to_le_bytes).collect()
}

fn pad(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(ALIGNED), 0);
}

/// One block of a version resource: its length, its value's, whether that is text, its name, its value
/// and the blocks inside.
fn block(name: &str, value: &[u8], text: bool, inside: &[Vec<u8>]) -> Vec<u8> {
    let length = if text { value.len() / 2 } else { value.len() };
    let mut bytes = vec![0, 0];
    bytes.extend((length as u16).to_le_bytes());
    bytes.extend(u16::from(text).to_le_bytes());
    bytes.extend(wide(name));
    pad(&mut bytes);
    bytes.extend(value);
    for inner in inside {
        pad(&mut bytes);
        bytes.extend(inner);
    }
    let whole = (bytes.len() as u16).to_le_bytes();
    bytes[..whole.len()].copy_from_slice(&whole);
    bytes
}

/// VS_FIXEDFILEINFO of `version`.
fn fixed(version: &str) -> Vec<u8> {
    let mut numbers = version.split('.').map(|number| number.parse().unwrap_or(0));
    let mut next = || numbers.next().unwrap_or(0u32);
    let (high, low) = ((next() << 16) | next(), next() << 16);
    let mut words = vec![FIXED_MARK, FIXED_VERSION, high, low, high, low];
    words.extend([FIXED_FLAGS, 0, FOR_WINDOWS, A_DLL, 0, 0, 0]);
    words.into_iter().flat_map(u32::to_le_bytes).collect()
}

fn version_info(version: &str, description: &str) -> Vec<u8> {
    let versions = [
        ("FileDescription", description),
        ("FileVersion", version),
        ("ProductVersion", version),
    ];
    let texts: Vec<Vec<u8>> = (TEXTS.into_iter().chain(versions))
        .map(|(name, text)| block(name, &wide(text), true, &[]))
        .collect();
    let table = block(&format!("{LANGUAGE:04x}{UTF16:04x}"), &[], true, &texts);
    let spoken = [LANGUAGE.to_le_bytes(), UTF16.to_le_bytes()].concat();
    let spoken = block("Translation", &spoken, false, &[]);
    let inside = [
        block("StringFileInfo", &[], true, &[table]),
        block("VarFileInfo", &[], true, &[spoken]),
    ];
    block("VS_VERSION_INFO", &fixed(version), false, &inside)
}

/// A `.res` entry whose type and name are numbers.
fn entry(kind: u16, name: u16, flags: u16, language: u16, data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend((data.len() as u32).to_le_bytes());
    bytes.extend(ENTRY_HEADER.to_le_bytes());
    // After the type and the name: the data's version (two words), and at the end two numbers unused.
    let words = [
        A_NUMBER, kind, A_NUMBER, name, 0, 0, flags, language, 0, 0, 0, 0,
    ];
    bytes.extend(words.into_iter().flat_map(u16::to_le_bytes));
    bytes.extend(data);
    pad(&mut bytes);
    bytes
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let of = |name: &str| std::env::var(name).unwrap_or_default();
    if of("CARGO_CFG_TARGET_ENV") != "msvc" {
        return;
    }
    // An empty first entry marks the file as one of 32-bit resources.
    let mut resource = entry(0, 0, 0, 0, &[]);
    let updater = std::env::var_os("CARGO_FEATURE_UPDATER").is_some();
    let description = if updater { INSTALLS } else { PACKED };
    let info = version_info(&of("CARGO_PKG_VERSION"), description);
    resource.extend(entry(VERSION_TYPE, 1, FLAGS, LANGUAGE, &info));
    let path = Path::new(&of("OUT_DIR")).join("version.res");
    std::fs::write(&path, resource).expect("the version resource is written");
    println!("cargo::rustc-cdylib-link-arg={}", path.display());
    // No time of the build and no path of this PC in it.
    println!("cargo::rustc-cdylib-link-arg=/Brepro");
    println!("cargo::rustc-cdylib-link-arg=/PDBALTPATH:romevi.pdb");
}
