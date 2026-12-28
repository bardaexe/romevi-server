// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An entity's rotation and a vehicle's doors, as resources call them: real resources started in
//! a runtime. Their arguments are checked where entities exist (the server's tests).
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
    ]);
    CachedResource {
        info: resource::ResourceInfo {
            name: name.into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

fn started(name: &str, script: &str) -> Runtime {
    let mut runtime = Runtime::new();
    runtime.start(&bundle(name, script)).unwrap();
    runtime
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

/// The rotation and door methods are an entity's and a vehicle's own: called on the class, they
/// say how to call them.
#[test]
fn rotation_and_door_methods_are_called_on_an_entity() {
    let mut runtime = started(
        "probe",
        r#"
        for _, get in ipairs({
            function() return Entity.GetRotation end,
            function() return Entity.SetRotation end,
            function() return Vehicle.IsDoorOpen end,
            function() return Vehicle.GetOpenDoors end,
            function() return Vehicle.SetDoorOpen end,
        }) do
            local ok, why = pcall(get)
            print(ok, why)
        end
        "#,
    );
    let log = printed(&mut runtime);
    let calls = [
        "entity:GetRotation(...)",
        "entity:SetRotation(...)",
        "vehicle:IsDoorOpen(...)",
        "vehicle:GetOpenDoors(...)",
        "vehicle:SetDoorOpen(...)",
    ];
    assert_eq!(log.len(), calls.len(), "{log:#?}");
    for (line, call) in log.iter().zip(calls) {
        assert!(
            line.starts_with("false ") && line.contains(&format!("with a colon: {call}")),
            "{line}"
        );
    }
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
}
