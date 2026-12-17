// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Starting and stopping resources: what fails is flagged and named, categories, dependencies,
//! the start list.

use crate::resources::host::Host;
use crate::resources::tests::Fixture;
use romevi_session::Error;

#[test]
fn a_broken_resource_is_flagged_and_left_out_while_the_rest_run() {
    let fixture = Fixture::new();
    fixture.resource(
        "good",
        "script 'server.lua'",
        "Resource.Export('ready', function() return true end)",
    );
    fixture.resource("bad_manifest", "script 'server.lua'; this is not lua", "");
    fixture.resource(
        "bad_script",
        "script 'server.lua'",
        "error('broken on start')",
    );
    fixture.resource(
        "needs_bad",
        "dependency 'bad_script'; script 'server.lua'",
        "",
    );
    fixture.resource(
        "needs_good",
        "dependency 'good'; script 'server.lua'",
        "assert(Resource.Import('good').ready())",
    );
    let starts = [
        "good",
        "bad_manifest",
        "missing_folder",
        "bad_script",
        "needs_bad",
        "needs_good",
    ];
    let mut host = fixture.host(&starts);
    assert_eq!(host.runtime.names(), ["good", "needs_good"]);
    assert_eq!(
        host.bundles
            .iter()
            .map(|b| b.info.name.as_str())
            .collect::<Vec<_>>(),
        ["good", "needs_good"]
    );
    let mut failed: Vec<_> = host.failed.iter().map(|(name, _)| name.as_str()).collect();
    failed.sort_unstable();
    assert_eq!(
        failed,
        ["bad_manifest", "bad_script", "missing_folder", "needs_bad"]
    );
    // Players are never offered a resource that did not start.
    assert!(matches!(host.frame("UI bad_script"), Err(Error::Resource)));
    // Refreshing keeps the same outcome rather than failing.
    host.console("refresh").unwrap();
    assert_eq!(host.runtime.names(), ["good", "needs_good"]);
}

#[test]
fn a_resource_that_does_not_start_says_what_is_wrong_and_where() {
    let fixture = Fixture::new();
    fixture.resource(
        "bad_script",
        "script 'server.lua'",
        "\nlocal x = nil\nx.y = 1",
    );
    fixture.resource("bad_syntax", "script 'server.lua'", "function(");
    fixture.resource("missing_file", "script 'nope.lua'", "");
    fixture.resource(
        "web_page",
        "description 'a page'\nfiles {\n  'html/index.html'\n}",
        "",
    );
    fixture.resource("needs_web", "dependency 'web_page'", "");
    fixture.resource("loop_a", "dependency 'loop_b'", "");
    fixture.resource("loop_b", "dependency 'loop_a'", "");
    std::fs::create_dir_all(fixture.0.join("no_manifest")).unwrap();
    std::fs::write(fixture.0.join("no_manifest/server.lua"), "print('hi')").unwrap();
    let host = fixture.host(&[
        "bad_script",
        "bad_syntax",
        "missing_file",
        "web_page",
        "needs_web",
        "loop_a",
        "no_manifest",
        "absent",
        "Upper",
    ]);
    let why = |name: &str| {
        host.failed
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, why)| why.clone())
            .unwrap_or_else(|| panic!("{name} did not fail: {:?}", host.failed))
    };
    assert_eq!(
        why("bad_script"),
        "server.lua line 3: attempt to index a nil value (local 'x')"
    );
    assert_eq!(
        why("bad_syntax"),
        "server.lua line 1: this is not valid Lua: <name> expected near '('"
    );
    assert_eq!(
        why("missing_file"),
        format!(
            "`scripts` names nope.lua, which does not exist in {}",
            fixture.0.join("missing_file").display()
        )
    );
    assert!(
        why("web_page").starts_with(
            "manifest.lua:2: in `files`, `html/index.html` is not a .lua, .json or .txt file"
        ),
        "{}",
        why("web_page")
    );
    assert!(
        why("needs_web")
            .starts_with("it depends on `web_page`, which did not load: manifest.lua:2:"),
        "{}",
        why("needs_web")
    );
    assert!(
        why("loop_a").contains("cycle (loop_a → loop_b → loop_a)"),
        "{}",
        why("loop_a")
    );
    assert!(
        why("no_manifest").ends_with("has no manifest.lua; every resource needs one, listing its scripts (scripts { 'server.lua' })"),
        "{}",
        why("no_manifest")
    );
    assert_eq!(
        why("absent"),
        format!(
            "there is no folder called `absent` in {} (nor in a [category] folder inside it)",
            fixture.0.display()
        )
    );
    assert!(why("Upper").contains("has capital letters"));
    for (_, why) in &host.failed {
        assert!(!why.contains("invalid session message"), "{why}");
    }
}

#[test]
fn category_folders_hold_resources_and_start_together() {
    let fixture = Fixture::new();
    fixture.resource("[core]/alpha", "script 'server.lua'", "");
    fixture.resource("[core]/beta", "dependency 'gamma'; script 'server.lua'", "");
    fixture.resource("[core]/[deep]/gamma", "script 'server.lua'", "");
    fixture.resource("[gameplay]/delta", "script 'server.lua'", "");
    fixture.resource("top", "dependency 'delta'; script 'server.lua'", "");
    // A name is its folder's name, wherever the folder is.
    let mut host = fixture.host(&["[core]", "top", "[nothing]"]);
    assert_eq!(
        host.runtime.names(),
        ["alpha", "beta", "delta", "gamma", "top"]
    );
    assert_eq!(
        host.failed,
        [(
            "[nothing]".to_owned(),
            format!(
                "there is no category folder called `[nothing]` in {} (categories are folders \
                 whose name is in brackets, such as resources/[core])",
                fixture.0.display()
            )
        )]
    );
    let (states, categories) = host.states();
    assert_eq!(categories, ["[core]", "[deep]", "[gameplay]"]);
    assert_eq!(
        states
            .iter()
            .find(|s| s.name == "gamma")
            .and_then(|s| s.category.as_deref()),
        Some("[core]/[deep]")
    );

    // The console runs a category's resources together, dependants stopped first.
    host.console("stop [core]").unwrap();
    assert_eq!(host.runtime.names(), ["delta", "top"]);
    assert!(host.console("stop [core]").is_err(), "nothing runs");
    host.console("start [deep]").unwrap();
    assert_eq!(host.runtime.names(), ["delta", "gamma", "top"]);
    host.console("ensure [core]").unwrap();
    assert_eq!(
        host.runtime.names(),
        ["alpha", "beta", "delta", "gamma", "top"]
    );
    host.console("restart [core]").unwrap();
    assert_eq!(host.runtime.names().len(), 5);
    // delta is needed by top, which is outside [gameplay]: it says so and stays.
    let error = host.console("stop [gameplay]").unwrap_err().to_string();
    assert!(error.contains("1 of 1 did not stop"), "{error}");
    assert!(host.running_names().contains(&"delta".to_owned()));
    assert!(
        host.console("start [nothing]")
            .unwrap_err()
            .to_string()
            .contains("there is no category folder called [nothing]")
    );
    // A single resource inside a category starts by its name.
    host.console("stop beta").unwrap();
    host.console("start beta").unwrap();
}

#[test]
fn two_folders_of_one_name_are_refused_naming_both() {
    let fixture = Fixture::new();
    fixture.resource("[a]/twin", "script 'server.lua'", "");
    fixture.resource("[b]/[c]/twin", "script 'server.lua'", "");
    fixture.resource("[b]/single", "script 'server.lua'", "");
    let host = fixture.host(&["twin", "[b]"]);
    assert_eq!(host.runtime.names(), ["single"]);
    let why = &host.failed.iter().find(|(n, _)| n == "twin").unwrap().1;
    assert_eq!(
        why,
        &format!(
            "2 folders are called `twin`: {} and {}; a resource is named after its folder, so \
             rename all but one",
            fixture.0.join("[a]").join("twin").display(),
            fixture.0.join("[b]").join("[c]").join("twin").display()
        )
    );
}

/// A resource's scripts, run in the order `scripts` lists them, and its data files are the
/// server's own: players are offered a resource's name and version, never a file of it.
#[test]
fn a_resource_s_scripts_and_files_stay_on_the_server() {
    let fixture = Fixture::new();
    fixture.resource(
        "native",
        "scripts { 'shared.lua', 'server.lua' }\nfile 'data.json'",
        "assert(Shared == 1 and Resource.LoadFile('data.json') == '{}')",
    );
    std::fs::write(fixture.0.join("native/shared.lua"), "Shared = 1").unwrap();
    std::fs::write(fixture.0.join("native/data.json"), "{}").unwrap();
    let mut host = fixture.host(&["native"]);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(host.running_names(), ["native"]);
    assert!(
        host.frame("RESOURCES")
            .unwrap()
            .starts_with("RESOURCES 1 native:")
    );
    assert!(matches!(host.frame("UI native").as_deref(), Ok("UI 0 -")));
    for gone in ["FILES native", "FETCH native shared.lua 0"] {
        assert!(matches!(host.frame(gone), Err(Error::BadFrame)), "{gone}");
    }
}

#[test]
fn dependencies_start_first_cycles_fail_and_files_stay_on_the_server() {
    let fixture = Fixture::new();
    fixture.resource(
        "base",
        "script 'server.lua'",
        "Resource.Export('ready', function() return true end)",
    );
    fixture.resource(
        "consumer",
        "dependency 'base'; script 'server.lua'",
        "assert(Resource.Import('base').ready())",
    );
    let mut host = fixture.host(&["consumer"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    let names = |host: &Host| {
        host.bundles
            .iter()
            .map(|bundle| bundle.info.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&host), ["base", "consumer"]);
    let listed = host.frame("RESOURCES").unwrap();
    assert!(listed.starts_with("RESOURCES 2 base:"), "{listed}");
    for gone in ["FILES base", "FETCH base server.lua 0"] {
        assert!(matches!(host.frame(gone), Err(Error::BadFrame)), "{gone}");
    }
    let refused = host.console("stop base").unwrap_err().to_string();
    assert_eq!(refused, "consumer depends on base; stop it first");
    host.console("restart consumer").unwrap();
    assert_eq!(host.running_names(), ["base", "consumer"]);
    drop(host);

    // Each depends on the other now: neither loads.
    fixture.resource("base", "dependency 'consumer'; script 'server.lua'", "");
    let host = Host::with_starts(
        fixture.0.clone(),
        fixture.0.join("again.sqlite"),
        vec!["consumer".into()],
    )
    .unwrap();
    assert!(host.bundles.is_empty());
    let why = &host
        .failed
        .iter()
        .find(|(name, _)| name == "consumer")
        .expect("consumer failed")
        .1;
    assert!(why.contains("cycle"), "{why}");
}

#[test]
fn a_host_without_a_resources_folder_runs_without_resources() {
    let fixture = Fixture::new();
    let host = Host::with_starts(
        fixture.0.join("nowhere"),
        fixture.0.join("framework.sqlite"),
        vec!["anything".into()],
    )
    .unwrap();
    assert!(host.bundles.is_empty());
    assert_eq!(host.failed.len(), 1, "{:?}", host.failed);
}

#[test]
fn only_what_the_start_list_names_starts() {
    let fixture = Fixture::new();
    fixture.resource("base", "script 'server.lua'", "");
    fixture.resource("consumer", "dependency 'base'; script 'server.lua'", "");
    fixture.resource("unused", "script 'server.lua'", "error('never started')");
    let mut host = fixture.host(&["consumer"]);
    assert_eq!(host.running_names(), ["base", "consumer"]);
    host.console("refresh").unwrap();
    assert_eq!(host.bundles.len(), 2);
    assert_eq!(host.running_names(), ["base", "consumer"]);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

/// A resource with only pages drawn into the world has a page bundle without a page over the
/// screen, a version that names them, and a page that is not there refused by its key.
#[test]
fn a_resource_with_only_pages_for_the_world_offers_them_to_the_games() {
    let fixture = Fixture::new();
    fixture.resource("signs", "script 'server.lua'\ndui_page 'ui/clock.html'", "");
    std::fs::create_dir_all(fixture.0.join("signs/ui")).unwrap();
    std::fs::write(fixture.0.join("signs/ui/clock.html"), "<!doctype html>").unwrap();
    fixture.resource(
        "missing",
        "script 'server.lua'\ndui_page 'ui/none.html'",
        "",
    );
    let mut host = fixture.host(&["signs", "missing"]);
    assert_eq!(host.runtime.names(), ["signs"]);
    let failed = &host
        .failed
        .iter()
        .find(|(name, _)| name == "missing")
        .unwrap()
        .1;
    assert!(failed.contains("`dui_pages` is ui/none.html"), "{failed}");
    let ui = host.bundles[0].ui.as_ref().unwrap();
    assert!(ui.index.page.is_none());
    assert_eq!(ui.index.dui_pages, ["ui/clock.html"]);
    assert!(host.frame("UI signs").unwrap().starts_with("UI "));
    // `Nui.Send` and the like are for a page over the screen: this resource has none.
    assert!(!host.has_page("signs", "Nui.Send"));
}
