// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use romevi_session::assets::limits::MAX_DATA_FILES;

fn read(source: &str) -> Manifest {
    Manifest::parse(source.as_bytes()).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn error(source: &str) -> String {
    match Manifest::parse(source.as_bytes()) {
        Ok(manifest) => panic!("{source}\nis read as {manifest:?}"),
        Err(error) => error.to_string(),
    }
}

/// Each source is refused, in words that hold the text beside it.
fn refused(cases: &[(&str, &str)]) {
    for (source, says) in cases {
        let error = error(source);
        assert!(error.contains(says), "{source}\nsays: {error}\nnot: {says}");
    }
}

/// `count` names in quotes, as the inside of a list.
fn names(count: usize, name: impl Fn(usize) -> String) -> String {
    let names: Vec<String> = (0..count).map(|n| format!("{:?}", name(n))).collect();
    names.join(", ")
}

#[test]
fn every_key_is_read() {
    let manifest = read(
        r#"
# What it is.
description = "A HUD that shows your health"
author = 'Ana "A" Lima'
version = "1.0.0"
compatible_mode = true

scripts = [
    "config.lua", # first
    "server.lua",
]
files = ["ui/**/*.png", "data/items.json"]
dependencies = ["base", "bank"]
needs_mods = ["benches"]
ui_page = "ui/index.html"
dui_pages = ["ui/clock.html"]
gfx_movies = ["hud/speed.gfx"]
ui_sites = ["https://cdn.example.com"]
replace = ["garage_sign.ztd"]
maps = ["maps/garage.lua"]

[permissions]
sites = "The map"
email = "We send your receipts there"

[[data_files]]
file = "data/shelf.zmt"
as = "Zion2/HandlingInfo"

[[data_files]]
file = "data/list.xml"
as = "common:/data/dlclist.xml"
"#,
    );
    let text = |text: &str| text.to_owned();
    let data = |file: &str, game_name: &str| DataFile {
        file: text(file),
        game_name: text(game_name),
    };
    let expected = Manifest {
        scripts: vec![text("config.lua"), text("server.lua")],
        files: vec![text("data/items.json")],
        dependencies: vec![text("base"), text("bank")],
        needs_mods: vec![text("benches")],
        ui_page: Some(text("ui/index.html")),
        dui_pages: vec![text("ui/clock.html")],
        gfx_movies: vec![text("hud/speed.gfx")],
        ui_files: vec![text("ui/**/*.png"), text("data/items.json")],
        ui_sites: vec![text("https://cdn.example.com")],
        permissions: vec![
            (text("email"), text("We send your receipts there")),
            (text("sites"), text("The map")),
        ],
        description: Some(text("A HUD that shows your health")),
        author: Some(text("Ana \"A\" Lima")),
        version: Some(text("1.0.0")),
        replace: vec![text("garage_sign.ztd")],
        data_files: vec![
            data("data/shelf.zmt", "zion2/handlinginfo"),
            data("data/list.xml", "common:/data/dlclist.xml"),
        ],
        maps: vec![text("maps/garage.lua")],
        compatible_mode: true,
        notes: Vec::new(),
    };
    assert_eq!(manifest, expected);
    assert_eq!(read(""), Manifest::default());
    assert!(!read("compatible_mode = false").compatible_mode);
}

#[test]
fn the_order_of_the_keys_and_the_way_a_table_is_written_mean_nothing() {
    let below = read(
        "scripts = ['a.lua']\n[permissions]\nemail = 'Receipts'\n\
         [[data_files]]\nfile = 'a.zmt'\nas = 'x/y'",
    );
    let inline = read(
        "data_files = [{ as = 'x/y', file = 'a.zmt' }]\r\n\
         permissions = { email = 'Receipts' }\r\nscripts = ['a.lua']\r\n",
    );
    assert_eq!(below, inline);
    // Notepad's byte order mark.
    let marked = Manifest::parse(b"\xEF\xBB\xBFscripts = ['a.lua']").unwrap();
    assert_eq!(marked.scripts, ["a.lua"]);
}

#[test]
fn every_other_key_is_an_error_that_names_it_and_its_line() {
    for (source, says) in [
        (
            "scripts = ['a.lua']\ngame = 'gta5'",
            "manifest.toml:2: unknown key 'game'",
        ),
        (
            "\nserver_scripts = ['a.lua']",
            "manifest.toml:2: 'server_scripts' is now 'scripts'",
        ),
        (
            "scirpts = ['a.lua']",
            "manifest.toml:1: unknown key 'scirpts' (did you mean 'scripts'?)",
        ),
        (
            "script = 'a.lua'",
            "manifest.toml:1: unknown key 'script' (did you mean 'scripts'?)",
        ),
        // The first mistake in the file counts, not the first by name.
        (
            "zebra = 1\nanimal = 2",
            "manifest.toml:1: unknown key 'zebra'",
        ),
    ] {
        assert_eq!(error(source), says);
    }
    refused(&[
        (
            "shared_scripts = ['a.lua']",
            "list those scripts first in 'scripts'",
        ),
        ("client_scripts = ['a.lua']", "'client_scripts' is gone"),
        (
            "legacy_client_scripts = 1",
            "'legacy_client_scripts' is gone",
        ),
    ]);
}

#[test]
fn a_value_of_the_wrong_kind_says_what_to_write() {
    refused(&[
        (
            "\nscripts = 'server.lua'",
            "manifest.toml:2: `scripts` takes a list, scripts = [\"server.lua\"], not text",
        ),
        ("maps = 5", "maps = [\"maps/garage.lua\"], not a number"),
        (
            "scripts = [\n  'a.lua',\n  42,\n]",
            "manifest.toml:3: `scripts` entry 2 is a number, not a name in quotes",
        ),
        ("version = 1.0", "`version` takes text in quotes"),
        (
            "ui_page = ['a.html']",
            "ui_page = \"ui/index.html\", not a list",
        ),
        (
            "compatible_mode = 'on'",
            "`compatible_mode` is true or false, compatible_mode = true, not text",
        ),
        ("permissions = ['email']", "`permissions` takes a table"),
        ("data_files = ['a.zmt']", "`data_files` entry 1 is text"),
        ("[data_files]\nfile = 'a.zmt'\nas = 'x'", "[[data_files]]"),
    ]);
}

#[test]
fn a_key_below_a_tables_line_is_told_to_go_above_it() {
    refused(&[
        (
            "[permissions]\nemail = 'x'\nscripts = ['a.lua']",
            "manifest.toml:3: `scripts` is a key of the manifest, not of [permissions]: write it above",
        ),
        (
            "[[data_files]]\nfile = 'a.zmt'\nas = 'x/y'\nmaps = []",
            "manifest.toml:4: `maps` is a key of the manifest, not of [[data_files]]",
        ),
    ]);
}

#[test]
fn text_that_is_not_toml_is_explained() {
    refused(&[
        (
            "scripts = []\n-- a comment",
            "manifest.toml:2: a comment begins with #",
        ),
        (
            "description = 'x'\nscripts { 'a.lua' }",
            "manifest.toml:2: a key and its value have a = between them: scripts = [\"server.lua\"]",
        ),
        ("version '1.0.0'", "version = \"...\""),
        (
            "version = '1'\n\nversion = '2'",
            "manifest.toml:3: this key or [table]",
        ),
        ("author = Ana", "manifest.toml:1: "),
        ("scripts = ['a.lua'", "manifest.toml:"),
    ]);
    let error = Manifest::parse(b"author = 'Ana'\nversion = '\xFF'").unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("manifest.toml:2: this is not UTF-8")
    );
}

#[test]
fn words_for_people_are_one_line_and_not_long() {
    let longest = "é".repeat(MAX_TEXT);
    let manifest = read(&format!("author = '{longest}'"));
    assert_eq!(manifest.author, Some(longest.clone()));
    refused(&[
        (
            &format!("author = '{longest}x'"),
            "`author` is one line of at most 200",
        ),
        ("version = \"a\\nb\"", "`version` is one line"),
    ]);
}

#[test]
fn names_and_paths_are_checked_on_their_own_line() {
    assert_eq!(
        error("description = 'x'\nscripts = ['server.lua']\nfiles = [\n 'html/index.html',\n]"),
        "manifest.toml:4: in `files`, `html/index.html` is not a .lua, .json, .txt or .png file; \
         scripts and their data are only those. A page's files (HTML, CSS, JavaScript, images, \
         fonts) go in `files` of a resource with `ui_page`"
    );
    refused(&[
        (
            "\n\nscripts = ['@base/init.lua']",
            "manifest.toml:3: in `scripts`, `@base/init.lua` names another resource's file",
        ),
        (
            "dependencies = ['PolyZone']",
            "in `dependencies`, `PolyZone` has capital letters",
        ),
        (
            "needs_mods = ['Benches']",
            "in `needs_mods`, `Benches` has capital letters",
        ),
        ("scripts = ['lib/*.lua']", "uses wildcards"),
    ]);
}

#[test]
fn a_resource_lists_at_most_63_files() {
    let scripts = |count| format!("scripts = [{}]", names(count, |n| format!("s{n}.lua")));
    assert_eq!(read(&scripts(MAX_LISTED)).scripts.len(), MAX_LISTED);
    refused(&[
        (
            &scripts(MAX_LISTED + 1),
            "it lists 64 files; a resource has at most 63",
        ),
        (
            &(scripts(MAX_LISTED) + "\nfiles = ['a.json']"),
            "it lists 64 files",
        ),
        (
            &format!(
                "dependencies = [{}]",
                names(MAX_ENTRIES + 1, |n| format!("r{n}"))
            ),
            "manifest.toml:1: `dependencies` lists 2049 entries; at most 2048",
        ),
    ]);
}

#[test]
fn a_page_takes_files_of_any_kind_and_patterns() {
    let manifest = read(
        "files = ['ui/dist/**/*', 'ui/Logo Big.png', 'data/items.json']\n\
         ui_page = 'ui/dist/index.html'\nscripts = ['server.lua']",
    );
    assert_eq!(
        manifest.ui_files,
        ["ui/dist/**/*", "ui/Logo Big.png", "data/items.json"]
    );
    // Scripts' data stays what it was; the rest is only the page's.
    assert_eq!(manifest.files, ["data/items.json"]);
    // Pictures are the scripts' only where no page has them, and count only there.
    let pictures = 80;
    let many = format!(
        "files = [{}]\n",
        names(pictures, |n| format!("ui/p{n}.png"))
    );
    for page in ["ui_page = 'ui/index.html'", "dui_pages = ['ui/index.html']"] {
        let manifest = read(&(many.clone() + page));
        assert!(manifest.files.is_empty());
        assert_eq!(manifest.ui_files.len(), pictures);
    }
    assert_eq!(read("files = ['icon.png']").files, ["icon.png"]);
    refused(&[
        (&many, "it lists 80 files"),
        (
            "files = ['ui/**/*']",
            "manifest.toml:1: in `files`, `ui/**/*` uses wildcards",
        ),
        ("ui_page = 'https://example.com/'", "a page on the web"),
        (
            "ui_page = 'a.html'\nfiles = ['../secret.html']",
            "manifest.toml:2: in `files`",
        ),
    ]);
}

#[test]
fn a_page_reaches_the_sites_it_lists_and_only_https_ones() {
    let manifest = read(
        "ui_sites = ['https://cdn.jsdelivr.net', 'https://Fonts.googleapis.com/', \
         'https://cdn.jsdelivr.net']",
    );
    assert_eq!(
        manifest.ui_sites,
        ["https://cdn.jsdelivr.net", "https://fonts.googleapis.com"]
    );
    let many = names(romevi_session::nui::MAX_SITES + 1, |n| {
        format!("https://s{n}.example.com")
    });
    refused(&[
        (
            "ui_page = 'a.html'\nui_sites = ['http://example.com']",
            "manifest.toml:2:",
        ),
        ("ui_sites = ['http://example.com']", "https only"),
        ("ui_sites = ['https://127.0.0.1']", "digits"),
        (&format!("ui_sites = [{many}]"), "at most 32 sites"),
    ]);
}

#[test]
fn pages_in_the_world_and_game_movies_are_listed_once_each_and_checked() {
    let manifest = read(
        "files = ['ui/*']\ndui_pages = ['ui/screen.html', 'ui/clock.html', 'ui/screen.html']\n\
         gfx_movies = ['hud/speed.gfx', 'hud/map.swf', 'hud/speed.gfx']",
    );
    assert_eq!(manifest.dui_pages, ["ui/screen.html", "ui/clock.html"]);
    assert_eq!(manifest.gfx_movies, ["hud/speed.gfx", "hud/map.swf"]);
    // Drawn pages' files are kept as a page's are.
    assert_eq!(manifest.ui_files, ["ui/*"]);
    let pages = names(romevi_session::nui::MAX_DUI_PAGES + 1, |n| {
        format!("p{n}.html")
    });
    let movies = names(romevi_session::gfx::limits::MAX_LISTED + 1, |n| {
        format!("m{n}.gfx")
    });
    refused(&[
        (
            "dui_pages = ['https://example.com/a.html']",
            "cannot be drawn",
        ),
        ("dui_pages = ['../a.html']", "in `dui_pages`"),
        (&format!("dui_pages = [{pages}]"), "at most 32 pages"),
        ("gfx_movies = ['hud/speed.png']", "ends in .gfx or .swf"),
        (&format!("gfx_movies = [{movies}]"), "at most 8 game movies"),
    ]);
}

#[test]
fn permissions_name_what_is_wanted_and_why() {
    let manifest = read("[permissions]\nlate_files = ' New cars '\nemail = 'Receipts'");
    let named = |name: &str, reason: &str| (name.to_owned(), reason.to_owned());
    assert_eq!(
        manifest.permissions,
        [named("email", "Receipts"), named("late_files", "New cars")]
    );
    assert!(manifest.wants("email") && !manifest.wants("about"));
    refused(&[
        (
            "[permissions]\nemial = 'x'",
            "manifest.toml:2: `permissions` has no `emial` (did you mean `email`?)",
        ),
        (
            "permissions = { camera = 'x' }",
            "`permissions` has no `camera`; it has ",
        ),
        ("permissions = { email = '' }", "`email` needs its reason"),
        ("permissions = { email = true }", "`email` needs its reason"),
        (
            "permissions = { email = \"a\\nb\" }",
            "one line of 1 to 120",
        ),
        (
            "[permissions]\nemail = 'a'\nemail = 'b'",
            "manifest.toml:3: this key or [table]",
        ),
    ]);
}

#[test]
fn streamed_assets_and_maps_are_checked() {
    let files: String = (0..=MAX_DATA_FILES)
        .map(|n| format!("[[data_files]]\nfile = 'd{n}.zmt'\nas = 'x/{n}'\n"))
        .collect();
    refused(&[
        ("replace = ['run.lua']", "in `replace`"),
        ("replace = ['a.meta']", "not a file `stream/` holds"),
        ("maps = ['maps/a.json']", "not a .lua file"),
        (
            "[[data_files]]\nfile = 'data/a.zmt'",
            "needs `file` and `as`",
        ),
        (
            "data_files = [{ file = 'a.zmt', as = 5 }]",
            "needs `file` and `as`",
        ),
        (
            "[[data_files]]\nfile = 'a.zmt'\nas = 'x'\ntype = 'y'",
            "manifest.toml:4: `data_files` has no `type`; it has file and as",
        ),
        ("data_files = [{ flie = 'a.zmt' }]", "did you mean `file`?"),
        (
            "data_files = [{ file = 'a.dll', as = 'x' }]",
            "in `data_files`",
        ),
        (
            "data_files = [{ file = 'a.zmt', as = '../x' }]",
            "game name",
        ),
        (
            "data_files = [{ file = 'a.zmt', as = 'x/y' }, { file = 'b.zmt', as = 'X/Y' }]",
            "both stand in for `x/y`",
        ),
        (&files, "at most 64 data files"),
    ]);
}

#[test]
fn the_manifest_of_a_folder_is_found_by_its_name() {
    let with = |present: &'static [&str]| find(move |name| present.contains(&name));
    assert_eq!(with(&[FILE]), Ok(Some(FILE)));
    assert_eq!(with(&["server.lua"]), Ok(None));
    assert_eq!(with(&["manifest.lua"]), Err(WrongName("manifest.lua")));
    assert_eq!(with(&["manifest.pluto"]), Err(WrongName("manifest.pluto")));
    assert_eq!(with(&["manifest.lua", FILE]), Ok(Some(FILE)));
    let beside = left_beside(FILE, |name| NOT_READ.contains(&name));
    assert_eq!(
        beside,
        [
            "manifest.lua is not read: manifest.toml is used; delete manifest.lua",
            "manifest.pluto is not read: manifest.toml is used; delete manifest.pluto"
        ]
    );
    for name in NAMES {
        assert!(is_manifest(name) && is_manifest(&name.to_uppercase()));
    }
    assert!(!is_manifest("ui/manifest.toml") && !is_manifest("manifest.json"));
}
