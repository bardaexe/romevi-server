// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::super::{FILE as NEW, find, left_beside};
use super::*;

fn read(source: &str) -> Manifest {
    parse(source.as_bytes()).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn error(source: &str) -> String {
    parse(source.as_bytes()).unwrap_err().to_string()
}

/// Both forms of the same manifests.
const PAIRS: [(&str, &str); 6] = [
    ("script 'server.lua'", "scripts = ['server.lua']"),
    ("compatible_mode 'on'", "compatible_mode = true"),
    (
        "description 'A \"HUD\" \\\\ health'\nauthor 'Ana'\nversion '1.0.0'\n\
         scripts { 'config.lua', 'server.lua' }\nscript 'db.lua'\nfile 'data/items.json'\n\
         dependency 'base'\ndependencies { 'bank' }\nneeds_mod 'benches'\ncompatible_mode 'off'",
        "description = 'A \"HUD\" \\ health'\nauthor = 'Ana'\nversion = '1.0.0'\n\
         scripts = ['config.lua', 'server.lua', 'db.lua']\nfiles = ['data/items.json']\n\
         dependencies = ['base', 'bank']\nneeds_mods = ['benches']",
    ),
    (
        "ui_page 'ui/index.html'\nfiles { 'ui/dist/**/*', 'ui/Logo Big.png', 'data/items.json' }\n\
         ui_sites { 'https://cdn.example.com' }\nui_site 'https://Fonts.example.com/'\n\
         dui_page 'ui/clock.html'\ngfx_movie 'hud/speed.gfx'",
        "ui_page = 'ui/index.html'\nfiles = ['ui/dist/**/*', 'ui/Logo Big.png', 'data/items.json']\n\
         ui_sites = ['https://cdn.example.com', 'https://fonts.example.com']\n\
         dui_pages = ['ui/clock.html']\ngfx_movies = ['hud/speed.gfx']",
    ),
    (
        "permissions { sites = 'The map', email = 'Receipts' }\npermissions { about = 'A card' }",
        "[permissions]\nabout = 'A card'\nemail = 'Receipts'\nsites = 'The map'",
    ),
    (
        "replace { 'garage_sign.ztd' }\nreplace 'stock_prop.zdr'\nmap 'maps/garage.lua'\n\
         data_file { file = 'data/shelf.zmt', as = 'Zion2/HandlingInfo' }\n\
         data_files { { file = 'data/list.xml', as = 'common:/data/dlclist.xml' } }",
        "replace = ['garage_sign.ztd', 'stock_prop.zdr']\nmaps = ['maps/garage.lua']\n\
         [[data_files]]\nfile = 'data/shelf.zmt'\nas = 'zion2/handlinginfo'\n\
         [[data_files]]\nfile = 'data/list.xml'\nas = 'common:/data/dlclist.xml'",
    ),
];

#[test]
fn both_forms_give_the_same_manifest_and_the_suggested_text_too() {
    for (lua, toml) in PAIRS {
        let old = read(lua);
        assert_eq!(old, Manifest::parse(toml.as_bytes()).unwrap(), "{lua}");
        let suggested = written(&old);
        assert_eq!(
            old,
            Manifest::parse(suggested.as_bytes()).unwrap(),
            "{suggested}"
        );
    }
}

#[test]
fn the_suggested_text_is_in_an_order_people_read() {
    let manifest = read(
        "data_file { file = 'data/shelf.zmt', as = 'garage/shelf' }\n\
         permissions { email = 'We send your \"receipts\" there' }\n\
         files { 'ui/index.html', 'ui/app.js', 'ui/style.css', 'ui/images/*.png', 'ui/fonts/title.woff2' }\n\
         ui_page 'ui/index.html'\nscripts { 'config.lua', 'server.lua' }\nversion '1.0.0'\n\
         description 'Shops'\ncompatible_mode 'on'",
    );
    let text = r#"description = "Shops"
version = "1.0.0"

compatible_mode = true
scripts = ["config.lua", "server.lua"]

ui_page = "ui/index.html"
files = [
    "ui/index.html",
    "ui/app.js",
    "ui/style.css",
    "ui/images/*.png",
    "ui/fonts/title.woff2",
]

[permissions]
email = "We send your \"receipts\" there"

[[data_files]]
file = "data/shelf.zmt"
as = "garage/shelf"
"#;
    assert_eq!(written(&manifest), text);
    let said = advice(&manifest);
    let (words, given) = said.split_once("\n\n").unwrap();
    assert!(words.contains("manifest.toml") && words.contains("delete manifest.lua"));
    assert_eq!(given, text);
    // The console indents what follows a message's first line: it still reads when copied.
    let indented = given.replace('\n', "\n                    ");
    assert_eq!(Manifest::parse(indented.as_bytes()).unwrap(), manifest);
}

#[test]
fn mistakes_name_this_file_and_the_line() {
    for (source, says) in [
        (
            "script 'a.lua'\ngame 'gta5'",
            "manifest.lua:2: unknown key 'game'",
        ),
        (
            "scirpt 'a.lua'",
            "manifest.lua:1: unknown key 'scirpt' (did you mean 'script'?)",
        ),
        (
            "\nserver_scripts { 'a.lua' }",
            "manifest.lua:2: 'server_scripts' is now 'scripts'",
        ),
        (
            "script 'server.lua'\nthis is not lua",
            "manifest.lua:2: this is not valid Pluto: syntax error near 'is'",
        ),
        (
            "scripts { 'a.lua', 42 }",
            "manifest.lua:1: `scripts` entry 2 is a number, not a quoted name",
        ),
    ] {
        assert_eq!(error(source), says);
    }
    for (source, says) in [
        ("\nscript '../a.lua'", "manifest.lua:2: in `scripts`"),
        ("version { '1' }", "`version` takes quoted text"),
        ("compatible_mode 'yes'", "is 'on' or 'off', not 'yes'"),
        (
            "ui_page 'a.html'\nui_page 'b.html'",
            "manifest.lua:2: `ui_page` is set twice",
        ),
        ("permissions { 'email' }", "gives each name its reason"),
        (
            "permissions { email = 'a' }\npermissions { email = 'b' }",
            "names `email` twice",
        ),
        ("data_file { file = 'data/a.zmt' }", "needs `file` and `as`"),
        ("data_files 'a.zmt'", "takes { file"),
        ("while true do end", "ran too long"),
        ("error('nope')", "manifest.lua:1: nope"),
    ] {
        assert!(error(source).contains(says), "{source}: {}", error(source));
    }
}

#[test]
fn the_new_manifest_counts_when_both_are_there() {
    assert_eq!(find(|name| name == FILE), Ok(Some(FILE)));
    assert_eq!(find(|name| [FILE, NEW].contains(&name)), Ok(Some(NEW)));
    assert_eq!(
        left_beside(NEW, |name| name == FILE),
        ["manifest.lua is not read: manifest.toml is used; delete manifest.lua"]
    );
    let toml = Manifest::parse_file(NEW, b"scripts = ['a.lua']").unwrap();
    assert_eq!(toml, Manifest::parse_file(FILE, b"script 'a.lua'").unwrap());
}

/// Every `manifest.lua` under the folder `MANIFEST_CORPUS` names is read, its suggested text
/// reads back as the same, and so does the `manifest.toml` beside it, if any.
/// `MANIFEST_CORPUS=<folder> cargo test -p romevi-script manifests_of -- --ignored --nocapture`
#[test]
#[ignore = "needs a folder of resources"]
fn manifests_of_a_folder_of_resources_are_read() {
    let root = std::env::var_os("MANIFEST_CORPUS").expect("MANIFEST_CORPUS");
    let mut folders = vec![std::path::PathBuf::from(root)];
    let (mut read, mut beside) = (0, 0);
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            if entry.path().is_dir() {
                folders.push(entry.path());
            }
        }
        let Ok(bytes) = std::fs::read(folder.join(FILE)) else {
            continue;
        };
        let shown = folder.display();
        let old = parse(&bytes).unwrap_or_else(|error| panic!("{shown}: {error}"));
        let suggested = written(&old);
        assert_eq!(
            old,
            Manifest::parse(suggested.as_bytes()).unwrap(),
            "{shown}"
        );
        read += 1;
        if let Ok(bytes) = std::fs::read(folder.join(NEW)) {
            assert_eq!(old, Manifest::parse(&bytes).unwrap(), "{shown}");
            beside += 1;
        }
    }
    println!("{read} manifests read, {beside} with both forms");
}
