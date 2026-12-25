// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::Manifest;

#[test]
fn scripts_files_and_dependencies_are_read_in_the_order_written() {
    let source = br#"
            description 'A HUD that shows your health'
            author 'Ana'
            version '1.0.0'
            scripts { 'config.lua', 'server.lua' }
            script 'db.lua'
            files { 'data/items.json' }
            dependency 'base'
            dependencies { 'bank' }
        "#;
    let manifest = Manifest::parse(source).unwrap();
    assert!(manifest.ui_page.is_none() && manifest.ui_files.is_empty());
    assert_eq!(manifest.scripts, ["config.lua", "server.lua", "db.lua"]);
    assert_eq!(manifest.files, ["data/items.json"]);
    assert_eq!(manifest.dependencies, ["base", "bank"]);
    assert_eq!(
        (
            manifest.description.as_deref(),
            manifest.author.as_deref(),
            manifest.version.as_deref()
        ),
        (
            Some("A HUD that shows your health"),
            Some("Ana"),
            Some("1.0.0")
        )
    );
    assert!(manifest.notes.is_empty(), "{:?}", manifest.notes);
}

#[test]
fn every_other_key_is_an_error_that_names_it_and_its_line() {
    let error = |source: &str| Manifest::parse(source.as_bytes()).unwrap_err().to_string();
    assert_eq!(
        error("script 'a.lua'\ngame 'gta5'"),
        "manifest.lua:2: unknown key 'game'"
    );
    assert_eq!(
        error("fx_version 'cerulean'"),
        "manifest.lua:1: unknown key 'fx_version'"
    );
    assert_eq!(
        error("\nserver_scripts { 'a.lua' }"),
        "manifest.lua:2: 'server_scripts' is now 'scripts'"
    );
    assert_eq!(
        error("server_script 'a.lua'"),
        "manifest.lua:1: 'server_script' is now 'script'"
    );
    assert!(error("shared_script 'a.lua'").contains("list those scripts first in 'scripts'"));
    for key in ["client_scripts", "client_script", "legacy_client_scripts"] {
        let text = error(&format!("{key} 'a.lua'"));
        assert!(text.contains(&format!("'{key}' is gone")), "{text}");
    }
    assert_eq!(
        error("scirpt 'a.lua'"),
        "manifest.lua:1: unknown key 'scirpt' (did you mean 'script'?)"
    );
    assert!(error("version { '1' }").contains("`version` takes quoted text"));
}

#[test]
fn a_page_reaches_the_sites_it_lists_and_only_https_ones() {
    let manifest = Manifest::parse(
        b"ui_page 'ui/index.html'\nfiles { 'ui/index.html' }\n\
              ui_sites { 'https://cdn.jsdelivr.net', 'https://Fonts.googleapis.com/' }\n\
              ui_site 'https://cdn.jsdelivr.net'",
    )
    .unwrap();
    assert_eq!(
        manifest.ui_sites,
        ["https://cdn.jsdelivr.net", "https://fonts.googleapis.com"]
    );
    let error = Manifest::parse(b"ui_page 'a.html'\nui_sites { 'http://example.com' }")
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("manifest.lua:2:") && error.contains("https only"),
        "{error}"
    );
    let error = Manifest::parse(b"ui_sites { 'https://127.0.0.1' }")
        .unwrap_err()
        .to_string();
    assert!(error.contains("digits"), "{error}");
    // The server's radio needs none of its pages.
    let manifest = Manifest::parse(b"ui_sites 'https://cdn.example.com'").unwrap();
    assert_eq!(manifest.ui_sites, ["https://cdn.example.com"]);
    assert!(manifest.notes.is_empty(), "{:?}", manifest.notes);
}

#[test]
fn permissions_name_what_is_wanted_and_why() {
    let manifest = Manifest::parse(
        b"permissions { email = 'We send your receipts there' }\n\
          permissions { late_files = ' New cars ', sites = 'The map' }",
    )
    .unwrap();
    let named = |name: &str, reason: &str| (name.to_owned(), reason.to_owned());
    assert_eq!(
        manifest.permissions,
        [
            named("email", "We send your receipts there"),
            named("late_files", "New cars"),
            named("sites", "The map")
        ]
    );
    assert!(manifest.wants("email") && !manifest.wants("about"));
    let error = |source: &str| Manifest::parse(source.as_bytes()).unwrap_err().to_string();
    for (source, wrong) in [
        ("permissions { emial = 'x' }", "did you mean `email`?"),
        (
            "permissions { camera = 'x' }",
            "`permissions` has no `camera`",
        ),
        ("permissions { 'email' }", "gives each name its reason"),
        ("permissions { email = '' }", "`email` needs its reason"),
        ("permissions { email = true }", "`email` needs its reason"),
        ("permissions { email = 'a\\nb' }", "one line of 1 to 120"),
        ("permissions 'email'", "takes a table"),
        (
            "permissions { email = 'a' }\npermissions { email = 'b' }",
            "manifest.lua:2: `permissions` names `email` twice",
        ),
    ] {
        assert!(error(source).contains(wrong), "{source}: {}", error(source));
    }
}

#[test]
fn refusals_name_the_line_and_what_is_wrong() {
    let error = |source: &str| Manifest::parse(source.as_bytes()).unwrap_err().to_string();
    assert_eq!(
        error("description 'x'\nscript 'server.lua'\nfiles {\n 'html/index.html',\n}"),
        "manifest.lua:3: in `files`, `html/index.html` is not a .pluto, .lua, .json, .txt or .png file; \
             scripts and their data are only those. A page's files (HTML, CSS, JavaScript, \
             images, fonts) go in `files` of a resource with `ui_page`"
    );
    assert!(error("\n\nscript '@ox_lib/init.lua'").starts_with(
        "manifest.lua:3: in `scripts`, `@ox_lib/init.lua` names another resource's file"
    ));
    assert!(
        error("dependency 'PolyZone'")
            .contains("manifest.lua:1: in `dependencies`, `PolyZone` has capital letters")
    );
    assert_eq!(
        error("script 'server.lua'\nthis is not lua"),
        "manifest.lua:2: this is not valid Pluto: syntax error near 'is'"
    );
    assert_eq!(
        error("scripts { 'a.lua', 42 }"),
        "manifest.lua:1: `scripts` entry 2 is a number, not a quoted name"
    );
    assert!(error("while true do end").contains("ran too long"));
    assert!(error("error('nope')").starts_with("manifest.lua:1: nope"));
}

#[test]
fn a_page_takes_files_of_any_kind_and_patterns() {
    let manifest = Manifest::parse(
            b"files { 'ui/dist/**/*', 'ui/Logo Big.png', 'data/items.json' }\nui_page 'ui/dist/index.html'\nscript 'server.lua'",
        )
        .unwrap();
    assert_eq!(manifest.ui_page.as_deref(), Some("ui/dist/index.html"));
    assert_eq!(
        manifest.ui_files,
        ["ui/dist/**/*", "ui/Logo Big.png", "data/items.json"]
    );
    // Scripts' data stays what it was; the rest is only the page's.
    assert_eq!(manifest.files, ["data/items.json"]);
    // Pictures are the scripts' only where no page has them, and count only there.
    let pictures = |from: usize| {
        let names: Vec<_> = (from..from + 40)
            .map(|n| format!("'ui/p{n}.png'"))
            .collect();
        format!("files {{ {} }}\n", names.join(", "))
    };
    let many = pictures(0) + &pictures(40);
    for page in ["ui_page 'ui/index.html'", "dui_page 'ui/index.html'"] {
        let manifest = Manifest::parse((many.clone() + page).as_bytes()).unwrap();
        assert!(manifest.files.is_empty());
        assert_eq!(manifest.ui_files.len(), 80);
    }
    assert_eq!(
        Manifest::parse(b"file 'icon.png'").unwrap().files,
        ["icon.png"]
    );
    let error = |source: &str| Manifest::parse(source.as_bytes()).unwrap_err().to_string();
    assert!(error(&many).contains("it lists 80 files"));
    assert!(
        error("files { 'ui/**/*' }")
            .starts_with("manifest.lua:1: in `files`, `ui/**/*` uses wildcards")
    );
    assert!(error("ui_page 'https://example.com/'").contains("a page on the web"));
    assert!(
        error("ui_page 'a.html'\nui_page 'b.html'")
            .contains("manifest.lua:2: `ui_page` is set twice")
    );
    assert!(
        error("ui_page 'a.html'\nfiles { '../secret.html' }")
            .contains("manifest.lua:2: in `files`")
    );
    assert!(error("ui_page { 'a.html' }").contains("takes a quoted file name"));
}

/// Every `manifest.lua` under the folder `MANIFEST_CORPUS` names, read as the server
/// reads it.
/// `MANIFEST_CORPUS=<folder> cargo test -p romevi-script manifests_of -- --ignored --nocapture`
#[test]
#[ignore = "needs a folder of resources"]
fn manifests_of_a_folder_of_resources_are_read() {
    let root = std::env::var_os("MANIFEST_CORPUS").expect("MANIFEST_CORPUS");
    let mut folders = vec![std::path::PathBuf::from(root)];
    let (mut read, mut pages) = (0, 0);
    let mut refused = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.file_name().is_some_and(|name| name == "manifest.lua") {
                match Manifest::parse(&std::fs::read(&path).unwrap()) {
                    Ok(manifest) => {
                        read += 1;
                        pages += usize::from(manifest.ui_page.is_some());
                    }
                    Err(error) => refused.push(format!("{}: {error}", path.display())),
                }
            }
        }
    }
    println!("{read} manifests read ({pages} with a page)");
    assert!(refused.is_empty(), "{refused:#?}");
}

#[test]
fn pages_drawn_into_the_world_are_listed_with_or_without_a_page_over_the_screen() {
    let manifest = Manifest::parse(
        b"files { 'ui/*' }\ndui_page 'ui/screen.html'\ndui_pages { 'ui/clock.html', 'ui/screen.html' }\n\
          ui_sites { 'https://cdn.example.com' }\nscript 'server.lua'",
    )
    .unwrap();
    assert!(manifest.ui_page.is_none());
    assert_eq!(manifest.dui_pages, ["ui/screen.html", "ui/clock.html"]);
    // Their files and sites are kept as a page's are.
    assert_eq!(manifest.ui_files, ["ui/*"]);
    assert_eq!(manifest.ui_sites, ["https://cdn.example.com"]);
    assert!(manifest.notes.is_empty(), "{:?}", manifest.notes);
    let both = Manifest::parse(b"ui_page 'a.html'\ndui_page 'b.html'").unwrap();
    assert_eq!(both.ui_page.as_deref(), Some("a.html"));
    assert_eq!(both.dui_pages, ["b.html"]);
    let error = |text: &str| Manifest::parse(text.as_bytes()).unwrap_err().to_string();
    assert!(error("dui_page 'https://example.com/a.html'").contains("cannot be drawn"));
    assert!(error("dui_page '../a.html'").contains("in `dui_page`"));
    assert!(error("dui_page(5)").contains("ui/screen.html"));
    let many: Vec<String> = (0..=romevi_session::nui::MAX_DUI_PAGES)
        .map(|n| format!("'p{n}.html'"))
        .collect();
    assert!(error(&format!("dui_pages {{ {} }}", many.join(", "))).contains("at most"));
}

#[test]
fn game_movies_are_listed_once_each_and_checked() {
    let manifest = Manifest::parse(
        b"gfx_movie 'hud/speed.gfx'\ngfx_movies { 'hud/map.swf', 'hud/speed.gfx' }",
    )
    .unwrap();
    assert_eq!(manifest.gfx_movies, ["hud/speed.gfx", "hud/map.swf"]);
    assert!(manifest.ui_page.is_none());
    assert!(
        Manifest::parse(b"script 'a.lua'")
            .unwrap()
            .gfx_movies
            .is_empty()
    );
    let error = |text: &str| Manifest::parse(text.as_bytes()).unwrap_err().to_string();
    assert!(error("gfx_movie 'hud/speed.png'").contains("ends in .gfx or .swf"));
    assert!(error("gfx_movie '../speed.gfx'").contains("in `gfx_movie`"));
    assert!(error("gfx_movie(5)").contains("hud/speed.gfx"));
    let many: Vec<String> = (0..=romevi_session::gfx::limits::MAX_LISTED)
        .map(|n| format!("'m{n}.gfx'"))
        .collect();
    assert!(error(&format!("gfx_movies {{ {} }}", many.join(", "))).contains("at most"));
}

#[test]
fn streamed_assets_and_maps_are_read_and_checked() {
    let manifest = Manifest::parse(
        b"script 'server.lua'\nreplace { 'garage_sign.ztd' }\nreplace 'stock_prop.zdr'\n\
          data_file { file = 'data/shelf.zmt', as = 'Zion2/HandlingInfo' }\n\
          data_files { { file = 'data/list.xml', as = 'common:/data/dlclist.xml' } }\n\
          maps { 'maps/garage.lua' }",
    )
    .unwrap();
    assert_eq!(manifest.replace, ["garage_sign.ztd", "stock_prop.zdr"]);
    assert_eq!(manifest.maps, ["maps/garage.lua"]);
    let named: Vec<(&str, &str)> = manifest
        .data_files
        .iter()
        .map(|data| (data.file.as_str(), data.game_name.as_str()))
        .collect();
    assert_eq!(
        named,
        [
            ("data/shelf.zmt", "zion2/handlinginfo"),
            ("data/list.xml", "common:/data/dlclist.xml")
        ]
    );
    let error = |source: &str| Manifest::parse(source.as_bytes()).unwrap_err().to_string();
    assert!(error("replace 'run.lua'").contains("in `replace`"));
    assert!(error("replace 'a.meta'").contains("not a file `stream/` holds"));
    assert!(error("maps 'maps/a.json'").contains("not a .pluto or .lua file"));
    assert!(error("data_file { file = 'data/a.zmt' }").contains("needs `file` and `as`"));
    assert!(error("data_file { file = 'data/a.dll', as = 'x' }").contains("in `data_file`"));
    assert!(error("data_file { file = 'data/a.zmt', as = '../x' }").contains("game name"));
    assert!(
        error("data_files { { file = 'a.zmt', as = 'x/y' }, { file = 'b.zmt', as = 'X/Y' } }")
            .contains("both stand in for `x/y`")
    );
    assert!(error("data_files 'a.zmt'").contains("takes { file"));
}
