// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Map` as resources use it: map files listed in the manifest place the resource's objects
//! before its scripts run, and `Map.Load` and `Map.Unload` bring them back and take them away.

use crate::resources::api::storage;
use romevi_script::Runtime;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A resource folder with `map` as `maps/garage.lua` and `script` as its script, started in a
/// runtime with a server's entities; the start's error, if any.
fn start(map: &str, script: &str) -> Result<(), String> {
    let root = std::env::temp_dir().join(format!(
        "romevi-map-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    let folder: PathBuf = root.join("garage");
    std::fs::create_dir_all(folder.join("maps")).unwrap();
    std::fs::write(
        folder.join("manifest.toml"),
        "scripts = ['server.lua']\nmaps = ['maps/garage.lua']",
    )
    .unwrap();
    std::fs::write(folder.join("maps").join("garage.lua"), map).unwrap();
    std::fs::write(folder.join("server.lua"), script).unwrap();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let mut runtime = Runtime::new();
    let db = storage::open(&root.join("framework.sqlite")).unwrap();
    storage::install(
        &mut runtime,
        db,
        Some(std::sync::Arc::downgrade(&server.shared)),
    );
    let loaded = crate::resources::catalog::load_selected(&root, &["garage".to_owned()]);
    let bundle = loaded.bundles.first().expect("the resource loads");
    let started = runtime
        .start(&bundle.scripts)
        .map_err(|error| error.to_string());
    let _ = std::fs::remove_dir_all(&root);
    started
}

const GARAGE: &str = r#"
return {
    { model = 'prop_toolchest_01', position = { x = 120.0, y = -45.5, z = 30.2 }, heading = 90.0 },
    { model = 'garage_shelf', position = { 122.0, -45.5, 30.2 }, frozen = false },
}
"#;

#[test]
fn the_manifests_maps_are_placed_before_the_scripts_and_come_and_go_by_name() {
    let script = r#"
        assert(Map.IsLoaded('garage'), 'loaded before the scripts')
        assert(Map.IsLoaded('maps/garage.lua'), 'by path too')
        local objects = Map.GetObjects('garage')
        assert(#objects == 2, 'two objects, not ' .. #objects)
        assert(objects[1]:IsFrozen(), 'frozen unless the placement says otherwise')
        assert(not objects[2]:IsFrozen(), 'frozen = false is kept')
        assert(Map.List()[1] == 'maps/garage.lua')
        assert(Map.Load('garage') == 2, 'a loaded map is not loaded twice')
        assert(Map.Unload('garage'))
        assert(not Map.IsLoaded('garage'))
        assert(not objects[1]:Exists(), 'its objects went with it')
        assert(not Map.Unload('garage'), 'nothing to unload twice')
        assert(Map.Load('garage') == 2)
        assert(not pcall(Map.Load, 'elsewhere'), 'only the manifest maps')
    "#;
    start(GARAGE, script).unwrap();
}

#[test]
fn a_placement_keeps_its_index_and_comes_back_as_the_map_has_it() {
    let script = r#"
        assert(Map.Restore('garage') == 0, 'nothing differs right after loading')
        local first = Map.GetObject('garage', 1)
        local second = Map.GetObject('garage', 2.0)
        assert(first:Delete())
        assert(Map.GetObject('garage', 1) == nil, 'a deleted placement is nil')
        assert(Map.GetObject('garage', 2) == second, 'the others keep their index')
        assert(Map.Restore('garage', 1) == 1, 'the deleted one is made again')
        local again = Map.GetObject('garage', 1)
        assert(again and again:Exists() and again:IsFrozen(), 'made as the map has it')
        assert(#Map.GetObjects('garage') == 2)
        again:SetPosition(Vector3(125.0, -40.0, 31.0))
        again:SetFrozen(false)
        again:SetCollision(false)
        assert(Map.Restore('garage') == 1, 'only the moved one changes')
        local at = again:GetPosition()
        assert(math.abs(at.x - 120.0) < 0.01 and math.abs(at.y + 45.5) < 0.01, 'put back')
        assert(math.abs(again:GetHeading() - 90.0) < 0.1, 'facing as placed')
        assert(again:IsFrozen() and again:HasCollision(), 'frozen and solid as placed')
        assert(Map.Restore('garage') == 0, 'a second restore changes nothing')
        assert(Map.Restore('garage', 2) == 0, 'nor one placement in place')
        assert(not pcall(Map.GetObject, 'garage', 3), 'past the last placement')
        assert(not pcall(Map.GetObject, 'garage', 0), 'indexes start at 1')
        assert(not pcall(Map.GetObject, 'garage', 1.5), 'a whole index')
        assert(not pcall(Map.Restore, 'garage', 3), 'past the last placement')
        assert(Map.Unload('garage'))
        assert(not pcall(Map.GetObject, 'garage', 1), 'not loaded')
        assert(not pcall(Map.Restore, 'garage'), 'not loaded')
    "#;
    start(GARAGE, script).unwrap();
}

#[test]
fn a_broken_map_stops_the_resource_from_starting() {
    let fails = |map: &str, wanted: &str| {
        let error = start(map, "").unwrap_err();
        assert!(error.contains(wanted), "{wanted}: {error}");
    };
    fails("return 'garage'", "not a list of placements");
    fails("print('hi') return {}", "print");
    fails("return { { model = 'prop_toolchest_01' } }", "placement 1");
    fails(
        "return { { model = 'prop_toolchest_01', position = { 1, 2, 3 }, colour = 'red' } }",
        "colour",
    );
    fails(
        "return { { model = 'prop_toolchest_01', position = { 1, 2, 3 }, frozen = 'yes' } }",
        "frozen",
    );
}
