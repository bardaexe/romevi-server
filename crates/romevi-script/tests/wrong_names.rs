// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a script reads when it names something a class does not have.
use romevi_script::{Outbound, Runtime};
use romevi_session::resource::{self, cache::CachedResource};
use std::collections::BTreeMap;

fn bundle(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        (
            "manifest.toml".to_owned(),
            b"scripts = ['main.lua']".to_vec(),
        ),
        ("main.lua".to_owned(), script.as_bytes().to_vec()),
        ("data/hello.txt".to_owned(), b"hello".to_vec()),
    ]);
    CachedResource {
        info: resource::ResourceInfo {
            name: name.into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

fn printed(runtime: &mut Runtime) -> Vec<String> {
    runtime
        .drain()
        .into_iter()
        .filter_map(|out| match out {
            Outbound::Log { message, .. } => Some(message),
            _ => None,
        })
        .collect()
}

fn clean(runtime: &Runtime) {
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
}

fn ana(runtime: &mut Runtime) {
    runtime.set_players(&[romevi_script::ScriptPlayer {
        id: 3,
        name: "Ana".into(),
        identifier: None,
        coords: None,
        dead: None,
        admin: true,
        account: None,
        health: None,
    }]);
}

fn with_ana(name: &str, script: &str) -> Runtime {
    let mut runtime = Runtime::new();
    ana(&mut runtime);
    runtime.start(&bundle(name, script)).unwrap();
    runtime
}

/// A wrong name on a class of many names is told by that name, well within what one run of a
/// script may do, however long it is.
#[test]
fn a_wrong_name_on_a_player_is_named_and_not_a_script_that_ran_too_long() {
    let mut runtime = with_ana(
        "probe",
        r#"
        local function try(f)
            local ok, why = pcall(f)
            print(ok and 'it has it' or tostring(why))
        end
        local player = Player.Get(3)
        try(function() return player:GetName() end)
        try(function() return player:NoSuch() end)
        try(function() return player.name end)
        try(function() player:SetCanBeTargettedByOtherPlayers(true) end)
        "#,
    );
    let log = printed(&mut runtime);
    assert_eq!(log.len(), 4, "{log:#?}");
    for (line, name) in log.iter().zip([
        "Player has no 'GetName'",
        "Player has no 'NoSuch'",
        "Player has no 'name'. Did you mean 'Name'?",
        "Player has no 'SetCanBeTargettedByOtherPlayers'",
    ]) {
        assert!(line.contains(name), "{line}\nshould have\n{name}");
    }
    clean(&runtime);
}
