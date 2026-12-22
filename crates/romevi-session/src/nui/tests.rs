// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::resource::PathProblem;
use std::collections::BTreeMap;

fn files(entries: &[(&str, &[u8])]) -> BTreeMap<String, Vec<u8>> {
    entries
        .iter()
        .map(|(path, bytes)| ((*path).to_owned(), bytes.to_vec()))
        .collect()
}

#[test]
fn an_index_round_trips_and_names_its_page() {
    let files = files(&[
        ("ui/index.html", b"<html></html>"),
        ("ui/assets/Gilroy Bold.woff2", &[0, 159, 146, 150]),
    ]);
    let index = UiIndex::build("ui/index.html", &files).unwrap();
    let bytes = index.encode().unwrap();
    assert_eq!(UiIndex::parse(&bytes).unwrap(), index);
    assert_eq!(index.size(), 17);
    assert_eq!(index.file("UI/Index.HTML").unwrap().path, "ui/index.html");
    assert!(index.file("ui/missing.css").is_none());
    // The page must be one of the files.
    assert!(UiIndex::build("ui/other.html", &files).is_err());
}

#[test]
fn an_index_may_have_pages_for_the_world_with_or_without_one_over_the_screen() {
    let files = files(&[
        ("ui/index.html", b"<html></html>"),
        ("ui/screen.html", b"<html>screen</html>"),
    ]);
    let screen = vec!["ui/screen.html".to_owned()];
    // Only a page drawn into the world: no `page` in its JSON.
    let index = UiIndex::build_pages(None, &screen, &files).unwrap();
    let bytes = index.encode().unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(!text.contains("\"page\"") && text.contains("\"dui_pages\":[\"ui/screen.html\"]"));
    assert_eq!(UiIndex::parse(&bytes).unwrap(), index);
    // Both; and an index with only a page over the screen reads and writes as it always did.
    let both = UiIndex::build_pages(Some("ui/index.html"), &screen, &files).unwrap();
    assert_eq!(UiIndex::parse(&both.encode().unwrap()).unwrap(), both);
    let plain = UiIndex::build("ui/index.html", &files).unwrap();
    let text = String::from_utf8(plain.encode().unwrap()).unwrap();
    assert!(text.starts_with("{\"page\":\"ui/index.html\",\"files\":") && !text.contains("dui"));
    // No page at all, a page for the world that is not a file, or too many.
    assert!(UiIndex::build_pages(None, &[], &files).is_err());
    assert!(UiIndex::build_pages(None, &["ui/missing.html".to_owned()], &files).is_err());
    let many = vec!["ui/screen.html".to_owned(); MAX_DUI_PAGES + 1];
    assert!(UiIndex::build_pages(None, &many, &files).is_err());
}

#[test]
fn an_index_may_have_game_movies_alone() {
    let files = files(&[
        ("hud/speed.gfx", b"GFX"),
        ("ui/index.html", b"<html></html>"),
    ]);
    let movies = vec!["hud/speed.gfx".to_owned()];
    let index = UiIndex::build_with_movies(None, &[], &movies, &files).unwrap();
    assert!(!index.has_pages());
    let bytes = index.encode().unwrap();
    assert!(
        String::from_utf8(bytes.clone())
            .unwrap()
            .contains("\"gfx_movies\":[\"hud/speed.gfx\"]")
    );
    assert_eq!(UiIndex::parse(&bytes).unwrap(), index);
    let with_page =
        UiIndex::build_with_movies(Some("ui/index.html"), &[], &movies, &files).unwrap();
    assert!(with_page.has_pages());
    // A movie that is not a file, or too many.
    assert!(UiIndex::build_with_movies(None, &[], &["hud/none.gfx".to_owned()], &files).is_err());
    let many = vec!["hud/speed.gfx".to_owned(); crate::gfx::limits::MAX_LISTED + 1];
    assert!(UiIndex::build_with_movies(None, &[], &many, &files).is_err());
}

#[test]
fn an_index_out_of_bounds_is_refused() {
    let parse = |json: serde_json::Value| UiIndex::parse(json.to_string().as_bytes());
    let hash = "0".repeat(64);
    let file =
        |path: &str, size: usize| serde_json::json!({"path": path, "size": size, "hash": hash});
    assert!(parse(serde_json::json!({"page": "a.html", "files": [file("a.html", 1)]})).is_ok());
    for bad in [
        serde_json::json!({"page": "a.html", "files": []}),
        serde_json::json!({"page": "a.html", "files": [file("../a.html", 1)]}),
        serde_json::json!({"page": "a.html", "files": [file("a.html", MAX_FILE + 1)]}),
        serde_json::json!({"page": "a.html", "files": [file("a.html", 1), file("A.HTML", 1)]}),
        serde_json::json!({"page": "a.html", "files": [{"path": "a.html", "size": 1, "hash": "xyz"}]}),
        serde_json::json!({"page": "a.html", "files": [file("a.html", 1)], "extra": 1}),
    ] {
        assert!(parse(bad.clone()).is_err(), "{bad}");
    }
    let many: Vec<_> = (0..5)
        .map(|i| file(&format!("f{i}.bin"), MAX_FILE))
        .chain([file("a.html", 1)])
        .collect();
    assert!(parse(serde_json::json!({"page": "a.html", "files": many})).is_err());
}

#[test]
fn page_paths_allow_web_names_but_stay_inside_the_resource() {
    for path in [
        "ui/dist/assets/Gilroy/Gilroy-Black.woff2",
        "html/My Image (1).PNG",
        "index.html",
    ] {
        assert!(check_path(path).is_ok(), "{path}");
    }
    for path in [
        "../index.html",
        "/index.html",
        "a//b.css",
        "a\\b.css",
        "c:/x.css",
        "@other/x.js",
        "ui/*.css",
        "ui/NUL.txt",
        "ui/a.",
    ] {
        assert!(check_path(path).is_err(), "{path}");
    }
}

#[test]
fn page_paths_say_what_is_wrong() {
    for (path, c) in [
        ("ui/a\"b.js", '"'),
        ("ui/a<b.js", '<'),
        ("ui/a>b.js", '>'),
        ("ui/a|b.js", '|'),
        ("ui/a\tb.js", '\t'),
    ] {
        assert_eq!(
            check_path(path),
            Err(PathProblem::Character(path.into(), c))
        );
    }
    assert_eq!(
        check_path("ui/x?.js"),
        Err(PathProblem::Wildcard("ui/x?.js".into()))
    );
    assert_eq!(
        check_path("ui/old /a.js"),
        Err(PathProblem::TrailingDot("ui/old /a.js".into()))
    );
    assert_eq!(
        check_path("ui/com9.png"),
        Err(PathProblem::Device("ui/com9.png".into()))
    );
    assert_eq!(
        check_path(&"a".repeat(193)),
        Err(PathProblem::TooLong("a".repeat(193)))
    );
    for path in [
        "ui/com0.png",
        "ui/console.js",
        "ui/a b/c.d.png",
        "ui/lpt10.js",
    ] {
        assert!(check_path(path).is_ok(), "{path}");
    }
}

#[test]
fn globs_match_within_and_across_folders() {
    assert!(glob(
        "ui/dist/assets/**.png",
        "ui/dist/assets/weapons/ak.png"
    ));
    assert!(glob("ui/dist/assets/**.png", "ui/dist/assets/ak.png"));
    assert!(!glob("ui/dist/assets/**.png", "ui/dist/app.js"));
    assert!(glob("ui/*.css", "ui/root.css"));
    assert!(!glob("ui/*.css", "ui/hud/main.css"));
    assert!(glob("ui/**/*", "ui/hud/main.css"));
    assert!(glob("ui/**/*.css", "ui/root.css"));
    assert!(glob("ui/**/*.css", "ui/a/b/root.css"));
    assert!(glob("html/**", "html/a/b.js"));
    assert!(glob("index.html", "index.html") && !glob("index.html", "index.htm"));
    assert!(is_glob("ui/**") && !is_glob("ui/index.html"));
}

#[test]
fn content_types_follow_the_extension() {
    assert_eq!(mime("ui/index.HTML"), "text/html");
    assert_eq!(mime("a/b.woff2"), "font/woff2");
    assert_eq!(mime("a.b/c"), "application/octet-stream");
}

#[test]
fn sites_are_https_hosts_on_the_web_and_nothing_else() {
    for (written, kept) in [
        ("https://cdn.jsdelivr.net", "https://cdn.jsdelivr.net"),
        (
            "HTTPS://Fonts.GoogleAPIs.com/",
            "https://fonts.googleapis.com",
        ),
        ("https://*.example.com", "https://*.example.com"),
        (
            "https://api.example.com:8443",
            "https://api.example.com:8443",
        ),
        ("https://api.example.com:443", "https://api.example.com"),
    ] {
        assert_eq!(check_site(written).as_deref(), Ok(kept), "{written}");
    }
    for refused in [
        "cdn.jsdelivr.net",
        "http://cdn.jsdelivr.net",
        "wss://chat.example.com",
        "https://cdn.jsdelivr.net/npm/x",
        "https://127.0.0.1",
        "https://localhost",
        "https://printer.local",
        "https://example",
        "https://*",
        "https://user@example.com",
        "https://example.com:0",
        "https://exa_mple.com",
    ] {
        assert!(check_site(refused).is_err(), "{refused}");
    }
    assert!(site_allows(
        "https://cdn.example.com",
        "CDN.example.com",
        443
    ));
    assert!(!site_allows(
        "https://cdn.example.com",
        "cdn.example.com",
        8443
    ));
    assert!(!site_allows(
        "https://cdn.example.com",
        "evil-cdn.example.com",
        443
    ));
    assert!(site_allows("https://*.example.com", "a.b.example.com", 443));
    assert!(site_allows("https://*.example.com", "example.com", 443));
    assert!(!site_allows("https://*.example.com", "badexample.com", 443));
    assert!(site_allows(
        "https://x.example.com:8443",
        "x.example.com",
        8443
    ));

    // An index carries them, and one that does not hold refuses the index.
    let mut index = UiIndex::build("a.html", &files(&[("a.html", b"<html></html>")])).unwrap();
    let plain = index.encode().unwrap();
    assert!(!String::from_utf8_lossy(&plain).contains("sites"));
    index.sites = vec!["https://cdn.example.com".into()];
    assert_eq!(UiIndex::parse(&index.encode().unwrap()).unwrap(), index);
    index.sites = vec!["http://cdn.example.com".into()];
    assert!(UiIndex::parse(&index.encode().unwrap()).is_err());
    index.sites = vec!["https://CDN.example.com".into()];
    assert!(UiIndex::parse(&index.encode().unwrap()).is_err());
}
