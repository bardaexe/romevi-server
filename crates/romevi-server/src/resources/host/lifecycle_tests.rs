// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Starting and stopping resources: what fails is flagged and named, categories, dependencies,
//! the start list.

use crate::resources::host::Host;
use crate::resources::tests::Fixture;
use romevi_session::{Error, resource};

#[test]
fn a_broken_resource_is_flagged_and_left_out_while_the_rest_run() {
    let fixture = Fixture::new();
    fixture.resource(
        "good",
        "scripts = ['server.lua']",
        "Resource.Export('ready', function() return true end)",
    );
    fixture.resource(
        "bad_manifest",
        "scripts = ['server.lua']\nthis is not toml",
        "",
    );
    fixture.resource(
        "bad_script",
        "scripts = ['server.lua']",
        "error('broken on start')",
    );
    fixture.resource(
        "needs_bad",
        "dependencies = ['bad_script']\nscripts = ['server.lua']",
        "",
    );
    fixture.resource(
        "needs_good",
        "dependencies = ['good']\nscripts = ['server.lua']",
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
        "scripts = ['server.lua']",
        "\nlocal x = nil\nx.y = 1",
    );
    fixture.resource("bad_syntax", "scripts = ['server.lua']", "function(");
    fixture.resource("missing_file", "scripts = ['nope.lua']", "");
    fixture.resource(
        "web_page",
        "description = 'a page'\nfiles = [\n  'html/index.html'\n]",
        "",
    );
    fixture.resource("needs_web", "dependencies = ['web_page']", "");
    fixture.resource("loop_a", "dependencies = ['loop_b']", "");
    fixture.resource("loop_b", "dependencies = ['loop_a']", "");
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
        "server.lua line 1: this is not valid Pluto: expected an identifier"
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
            "manifest.toml:3: in `files`, `html/index.html` is not a .lua, .json, .txt or .png file"
        ),
        "{}",
        why("web_page")
    );
    assert!(
        why("needs_web")
            .starts_with("it depends on `web_page`, which did not load: manifest.toml:3:"),
        "{}",
        why("needs_web")
    );
    assert!(
        why("loop_a").contains("cycle (loop_a → loop_b → loop_a)"),
        "{}",
        why("loop_a")
    );
    assert!(
        why("no_manifest").ends_with("has no manifest.toml; every resource needs one, listing its scripts (scripts = [\"server.lua\"])"),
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
    fixture.resource("[core]/alpha", "scripts = ['server.lua']", "");
    fixture.resource(
        "[core]/beta",
        "dependencies = ['gamma']\nscripts = ['server.lua']",
        "",
    );
    fixture.resource("[core]/[deep]/gamma", "scripts = ['server.lua']", "");
    fixture.resource("[gameplay]/delta", "scripts = ['server.lua']", "");
    fixture.resource(
        "top",
        "dependencies = ['delta']\nscripts = ['server.lua']",
        "",
    );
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
    fixture.resource("[a]/twin", "scripts = ['server.lua']", "");
    fixture.resource("[b]/[c]/twin", "scripts = ['server.lua']", "");
    fixture.resource("[b]/single", "scripts = ['server.lua']", "");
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
fn a_script_reads_the_bytes_of_a_picture_its_manifest_lists() {
    let fixture = Fixture::new();
    fixture.resource(
        "pictures",
        "scripts = ['server.lua']\nfiles = ['icon.png']",
        "assert(Resource.LoadFile('icon.png') == '\\x89PNG\\0\\xFF')\n\
         assert(Resource.LoadFile('other.png') == nil)",
    );
    std::fs::write(fixture.0.join("pictures/icon.png"), b"\x89PNG\0\xFF").unwrap();
    std::fs::write(fixture.0.join("pictures/other.png"), b"\x89PNG").unwrap();
    let host = fixture.host(&["pictures"]);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

#[test]
fn a_resource_s_scripts_and_files_stay_on_the_server() {
    let fixture = Fixture::new();
    fixture.resource(
        "native",
        "scripts = ['shared.lua', 'server.lua']\nfiles = ['data.json']",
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
            .starts_with("RESOURCES 1 0 ")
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
        "scripts = ['server.lua']",
        "Resource.Export('ready', function() return true end)",
    );
    fixture.resource(
        "consumer",
        "dependencies = ['base']\nscripts = ['server.lua']",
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
    let listed = resource::running(&host.frame("RESOURCES").unwrap()).unwrap();
    let listed_names: Vec<&str> = listed
        .resources
        .iter()
        .map(|info| info.name.as_str())
        .collect();
    assert_eq!(listed_names, ["base", "consumer"]);
    for gone in ["FILES base", "FETCH base server.lua 0"] {
        assert!(matches!(host.frame(gone), Err(Error::BadFrame)), "{gone}");
    }
    let refused = host.console("stop base").unwrap_err().to_string();
    assert_eq!(refused, "consumer depends on base; stop it first");
    host.console("restart consumer").unwrap();
    assert_eq!(host.running_names(), ["base", "consumer"]);
    drop(host);

    // Each depends on the other now: neither loads.
    fixture.resource(
        "base",
        "dependencies = ['consumer']\nscripts = ['server.lua']",
        "",
    );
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
    fixture.resource("base", "scripts = ['server.lua']", "");
    fixture.resource(
        "consumer",
        "dependencies = ['base']\nscripts = ['server.lua']",
        "",
    );
    fixture.resource(
        "unused",
        "scripts = ['server.lua']",
        "error('never started')",
    );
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
    fixture.resource(
        "signs",
        "scripts = ['server.lua']\ndui_pages = ['ui/clock.html']",
        "",
    );
    std::fs::create_dir_all(fixture.0.join("signs/ui")).unwrap();
    std::fs::write(fixture.0.join("signs/ui/clock.html"), "<!doctype html>").unwrap();
    fixture.resource(
        "missing",
        "scripts = ['server.lua']\ndui_pages = ['ui/none.html']",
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

/// No count of resources is too many: a category of 300 starts whole, and a game reads the
/// running ones page by page, the 65th and later included.
#[test]
fn a_category_of_hundreds_of_resources_starts_and_is_listed() {
    const COUNT: usize = 300;
    let fixture = Fixture::new();
    for index in 0..COUNT {
        fixture.resource(
            &format!("[many]/resource-{index:03}"),
            "scripts = ['server.lua']",
            "",
        );
    }
    let mut host = fixture.host(&["[many]"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert_eq!(host.runtime.names().len(), COUNT);
    let mut gathered = resource::Gathered::default();
    let listed = loop {
        let frame = host.frame(&resource::request(gathered.next())).unwrap();
        match gathered.take(resource::running(&frame).unwrap()).unwrap() {
            resource::Gathering::More => {}
            resource::Gathering::Done(listed) => break listed,
            resource::Gathering::Changed => panic!("nothing started or stopped"),
        }
    };
    let names: Vec<String> = listed.into_iter().map(|info| info.name).collect();
    let expected: Vec<String> = (0..COUNT).map(|i| format!("resource-{i:03}")).collect();
    assert_eq!(names, expected);
    host.console("stop resource-299").unwrap();
    assert_eq!(host.runtime.names().len(), COUNT - 1);
}

/// The resource `link-<index>` of a chain, depending on the next one (the last on none).
fn chain_link(fixture: &Fixture, index: usize, next: Option<usize>) {
    let manifest = match next {
        Some(next) => format!("dependencies = ['link-{next}']\nscripts = ['server.lua']"),
        None => "scripts = ['server.lua']".to_owned(),
    };
    fixture.resource(&format!("link-{index}"), &manifest, "");
}

/// A chain of dependencies of any depth loads, each resource after the one it needs: the
/// loader keeps its walk on a list of its own, so 1000 links do not run out of stack.
#[test]
fn a_chain_of_a_thousand_dependencies_loads_in_order() {
    const LINKS: usize = 1000;
    let fixture = Fixture::new();
    for index in 0..LINKS {
        chain_link(&fixture, index, (index + 1 < LINKS).then_some(index + 1));
    }
    let loaded = crate::resources::catalog::load_selected(&fixture.0, &["link-0".into()]);
    assert!(loaded.failed.is_empty(), "{:?}", loaded.failed);
    let order: Vec<String> = loaded
        .bundles
        .iter()
        .map(|bundle| bundle.info.name.clone())
        .collect();
    let expected: Vec<String> = (0..LINKS)
        .rev()
        .map(|index| format!("link-{index}"))
        .collect();
    assert_eq!(order, expected);
}

/// A cycle of dependencies is refused, its error naming the cycle in order; what needs a
/// resource of the cycle fails too, and the rest load.
#[test]
fn a_cycle_of_dependencies_is_refused_and_named() {
    let fixture = Fixture::new();
    chain_link(&fixture, 0, Some(1));
    chain_link(&fixture, 1, Some(2));
    chain_link(&fixture, 2, Some(0));
    chain_link(&fixture, 3, Some(1));
    fixture.resource("free", "scripts = ['server.lua']", "");
    let starts = ["link-0".to_owned(), "link-3".to_owned(), "free".to_owned()];
    let loaded = crate::resources::catalog::load_selected(&fixture.0, &starts);
    let names: Vec<&str> = loaded
        .bundles
        .iter()
        .map(|bundle| bundle.info.name.as_str())
        .collect();
    assert_eq!(names, ["free"]);
    let why = |name: &str| {
        loaded
            .failed
            .iter()
            .find(|(failed, _)| failed == name)
            .map(|(_, why)| why.clone())
            .unwrap_or_default()
    };
    let cycle = "link-0 → link-1 → link-2 → link-0";
    for name in ["link-0", "link-1", "link-2"] {
        assert!(why(name).contains(cycle), "{name}: {}", why(name));
    }
    let needs = why("link-3");
    assert!(needs.contains("it depends on `link-1`"), "{needs}");
    assert!(needs.contains(cycle), "{needs}");
}

#[test]
fn a_resource_that_fails_to_start_gives_back_what_its_scripts_took() {
    let fixture = Fixture::new();
    fixture.resource(
        "broken_club",
        "scripts = ['server.lua']",
        "Interior.At(Vector3(1, 2, 3)):SetEntitySet(7, true)\nerror('broken on start')",
    );
    fixture.resource(
        "probe",
        "scripts = ['server.lua']",
        "assert(not Interior.At(Vector3(1, 2, 3)):IsEntitySetOn(7), 'the set is still held')",
    );
    let host = fixture.host(&["broken_club", "probe"]);
    assert_eq!(host.runtime.names(), ["probe"], "{:?}", host.failed);
}
