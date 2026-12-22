// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pages drawn into the world from an in-game function: what `Dui` says to the framework, its
//! errors, and the DUIs going with their run.

use super::*;
use romevi_session::nui::dui;

#[test]
fn a_dui_is_made_placed_told_and_deleted_and_goes_with_its_run() {
    let mut world = World::new(
        r#"
        local Clock = InGameFunction(function()
            local clock = Dui.Create('ui/clock.html', { width = 512, height = 256 })
            clock:AddQuad('sign', {
                position = Vector3(10.0, 20.0, 30.0),
                rotation = Vector3(0.0, 0.0, 90.0),
                width = 4.0, height = 2.0,
            })
            clock:Send({ time = '12:00' })
            local other = Dui.Create('ui/clock.html')
            local deleted = other:Delete()
            local again = other:Delete()
            local ok, why = pcall(function() other:Send({}) end)
            Thread.Wait(0)
            return clock.Id, clock.Page, clock.Width, clock.Height, deleted, again, why
        end)
        Thread.Create(function() Results = { Clock:Run(1):Await() } end)
        "#,
    );
    world.frames(4);
    let results: Vec<mlua::Value> = world
        .global::<mlua::Table>("Results")
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .unwrap();
    let shown: Vec<String> = results.iter().map(|value| format!("{value:?}")).collect();
    assert_eq!(results.len(), 7, "{shown:?} {:?}", world.logs);
    assert!(
        shown[1].contains("ui/clock.html") && shown[6].contains("was deleted"),
        "{shown:?}"
    );
    assert_eq!(
        world.pages,
        [
            Page::DuiCreate {
                id: 1,
                resource: "hud".into(),
                page: "ui/clock.html".into(),
                picture: dui::Picture {
                    width: 512,
                    height: 256,
                    transparent: false,
                    fps: dui::DEFAULT_FPS,
                },
            },
            Page::DuiSurface {
                id: 1,
                name: "sign".into(),
                quad: dui::Quad {
                    position: [10.0, 20.0, 30.0],
                    rotation: [0.0, 0.0, 90.0],
                    width: 4.0,
                    height: 2.0,
                },
            },
            Page::DuiMessage {
                id: 1,
                data: json!({"time": "12:00"}),
            },
            Page::DuiCreate {
                id: 2,
                resource: "hud".into(),
                page: "ui/clock.html".into(),
                picture: dui::Picture {
                    width: dui::DEFAULT_SIZE.0,
                    height: dui::DEFAULT_SIZE.1,
                    transparent: false,
                    fps: dui::DEFAULT_FPS,
                },
            },
            Page::DuiDelete { id: 2 },
            // The run ended: the DUI it made goes.
            Page::DuiDelete { id: 1 },
        ]
    );
}

#[test]
fn a_wrong_dui_is_refused_with_the_reason() {
    let mut world = World::new(
        r#"
        local Try = InGameFunction(function(case)
            if case == 1 then Dui.Create('ui/a.html', { width = 4000 }) end
            if case == 2 then Dui.Create('https://example.com/a.html') end
            if case == 3 then Dui.Create('ui/a.html', { colour = 'red' }) end
            if case == 4 then Dui.Create('ui/a.html'):AddQuad('wall', { width = 1, height = 1 }) end
            if case == 5 then
                Dui.Create('ui/a.html'):AddQuad('wall', { position = Vector3(0, 0, 0), width = 0, height = 1 })
            end
            if case == 6 then for _ = 1, 5 do Dui.Create('ui/a.html', { width = 64, height = 64 }) end end
        end)
        Why = {}
        for case = 1, 6 do
            Try:Run(1, case):Then(nil, function(error) Why[case] = error end)
        end
        "#,
    );
    world.frames(4);
    let why: Vec<String> = world
        .global::<mlua::Table>("Why")
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .unwrap();
    let expected = [
        "width must be 64 to 1920",
        "dui_pages",
        "colour",
        "options.position is needed",
        "width must be more than 0",
        "at most 4 DUIs",
    ];
    assert_eq!(why.len(), expected.len(), "{why:?}");
    for (error, wanted) in why.iter().zip(expected) {
        assert!(error.contains(wanted), "{error} should say {wanted}");
    }
    // Every DUI a failed run made went with it.
    let made = world
        .pages
        .iter()
        .filter(|page| matches!(page, Page::DuiCreate { .. }))
        .count();
    let deleted = world
        .pages
        .iter()
        .filter(|page| matches!(page, Page::DuiDelete { .. }))
        .count();
    assert_eq!(made, deleted);
}

#[test]
fn a_dui_goes_on_the_phone_s_screen_only_at_its_size() {
    let mut world = World::new(
        r#"
        local Screen = InGameFunction(function()
            local screen = Dui.Create('ui/phone.html', { width = 512, height = 1024 })
            screen:SetOnPhone(true)
            local wide = Dui.Create('ui/phone.html', { width = 512, height = 256 })
            local ok, why = pcall(function() wide:SetOnPhone(true) end)
            screen:SetOnPhone(false)
            Thread.Wait(0)
            return ok, tostring(why)
        end)
        Thread.Create(function() Results = { Screen:Run(1):Await() } end)
        "#,
    );
    world.frames(4);
    let results: Vec<mlua::Value> = world
        .global::<mlua::Table>("Results")
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .unwrap();
    let shown: Vec<String> = results.iter().map(|value| format!("{value:?}")).collect();
    assert_eq!(results.len(), 2, "{shown:?} {:?}", world.logs);
    assert!(
        shown[0].contains("false") && shown[1].contains("512 by 1024"),
        "{shown:?}"
    );
    let phone: Vec<&Page> = world
        .pages
        .iter()
        .filter(|page| matches!(page, Page::DuiPhone { .. }))
        .collect();
    assert_eq!(
        phone,
        [
            &Page::DuiPhone { id: 1, on: true },
            &Page::DuiPhone { id: 1, on: false },
        ]
    );
}
