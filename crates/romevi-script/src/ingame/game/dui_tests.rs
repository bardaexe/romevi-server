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

/// Frames whose model screens are supported, with DUI 1 up on an entity from the second on.
fn screens(up: bool) -> Keys {
    use romevi_session::packet::{ModelScreen, ModelScreens};
    Keys {
        screens: ModelScreens {
            supported: true,
            up: up
                .then(|| ModelScreen {
                    dui: 1,
                    entity: "000000000000000000000000000000A1".into(),
                    model: 0x1111_2222_3333_4444,
                    position: [1.0, 2.0, 3.0],
                    shown: true,
                    used: true,
                    presses: vec![romevi_natives::joaat("INPUT_FRONTEND_ACCEPT")],
                })
                .into_iter()
                .collect(),
        },
        ..Keys::default()
    }
}

#[test]
fn a_dui_goes_on_a_model_s_screen_and_reads_it_while_it_is_up() {
    let mut world = World::new(
        r#"
        local Screen = InGameFunction(function()
            local glass = Dui.Create('ui/bank.html', { width = 1024, height = 768 })
            local before = glass:GetModelScreen()
            local claimed = glass:SetOnModelScreen({ 0x1111222233334444, 'prop_screen' }, { index = 0 })
            local phone = Dui.Create('ui/phone.html', { width = 512, height = 1024 })
            phone:SetOnPhone(true)
            local ok, why = pcall(function() phone:SetOnModelScreen(5) end)
            local onPhone = pcall(function() glass:SetOnPhone(true) end)
            local bad = pcall(function() glass:SetOnModelScreen({}) end)
            Thread.Wait(0)
            local now = glass:GetModelScreen()
            local pressed = glass:WasActionPressed('INPUT_FRONTEND_ACCEPT')
            local other = glass:WasActionPressed(5)
            local loose = pcall(function() glass:SetOnModelScreen(5, { hold = { 'INPUT_JUMP' } }) end)
            glass:SetOnModelScreen(nil)
            return before == nil, claimed, ok, tostring(why), onPhone, bad,
                now.model, now.position.z, now.shown, tostring(now.entity), now.used, pressed,
                other, loose
        end)
        Thread.Create(function() Results = { Screen:Run(1):Await() } end)
        "#,
    );
    world.frame(screens(false));
    world.frame(screens(true));
    world.frame(screens(true));
    world.frames(2);
    let results: Vec<mlua::Value> = world
        .global::<mlua::Table>("Results")
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .unwrap();
    let shown: Vec<String> = results.iter().map(|value| format!("{value:?}")).collect();
    assert_eq!(results.len(), 14, "{shown:?} {:?}", world.logs);
    assert_eq!(
        &shown[10..],
        [
            "Boolean(true)",
            "Boolean(true)",
            "Boolean(false)",
            "Boolean(false)"
        ],
        "{shown:?}"
    );
    assert_eq!(shown[0], "Boolean(true)", "{shown:?}");
    assert_eq!(shown[1], "Boolean(true)", "{shown:?}");
    assert!(
        shown[2] == "Boolean(false)" && shown[3].contains("phone"),
        "{shown:?}"
    );
    assert!(
        shown[4] == "Boolean(false)" && shown[5] == "Boolean(false)",
        "{shown:?}"
    );
    assert!(shown[6].contains("0x1111222233334444"), "{shown:?}");
    assert!(shown[9].contains("A1"), "{shown:?}");
    let claims: Vec<&Page> = world
        .pages
        .iter()
        .filter(|page| matches!(page, Page::DuiModelScreen { .. }))
        .collect();
    let named = romevi_natives::model_key("prop_screen");
    assert_eq!(
        claims,
        [
            &Page::DuiModelScreen {
                id: 1,
                models: vec![0x1111_2222_3333_4444, named],
                index: Some(0),
                used: false,
                hold: vec![],
            },
            &Page::DuiModelScreen {
                id: 1,
                models: vec![],
                index: None,
                used: false,
                hold: vec![],
            },
        ]
    );
}

#[test]
fn a_game_that_cannot_show_model_screens_answers_false() {
    let mut world = World::new(
        r#"
        local Screen = InGameFunction(function()
            local glass = Dui.Create('ui/bank.html', { width = 1024, height = 768 })
            Thread.Wait(0)
            return glass:SetOnModelScreen('prop_screen')
        end)
        Thread.Create(function() Results = { Screen:Run(1):Await() } end)
        "#,
    );
    world.frames(4);
    let results: Vec<bool> = world.global("Results");
    assert_eq!(results, [false]);
    assert!(
        !world
            .pages
            .iter()
            .any(|page| matches!(page, Page::DuiModelScreen { .. }))
    );
}

#[test]
fn a_used_screen_holds_the_actions_named_by_the_game_s_names_or_ids() {
    let mut world = World::new(
        r#"
        local Screen = InGameFunction(function()
            local glass = Dui.Create('ui/bank.html', { width = 1024, height = 768 })
            Thread.Wait(0)
            return glass:SetOnModelScreen('prop_screen', {
                use = true, hold = { 'INPUT_FRONTEND_ACCEPT', 0x4CF871D0 },
            })
        end)
        Thread.Create(function() Results = { Screen:Run(1):Await() } end)
        "#,
    );
    world.frame(screens(false));
    world.frame(screens(false));
    world.frames(2);
    let results: Vec<bool> = world.global("Results");
    assert_eq!(results, [true]);
    let held: Vec<&Page> = world
        .pages
        .iter()
        .filter(|page| matches!(page, Page::DuiModelScreen { .. }))
        .collect();
    assert_eq!(
        held,
        [&Page::DuiModelScreen {
            id: 1,
            models: vec![romevi_natives::model_key("prop_screen")],
            index: None,
            used: true,
            hold: vec![romevi_natives::joaat("INPUT_FRONTEND_ACCEPT"), 0x4CF8_71D0],
        }]
    );
}

#[test]
fn a_dui_on_a_surface_takes_the_focus_and_hears_who_has_it() {
    let mut world = World::new(
        r#"
        local Screen = InGameFunction(function()
            local page = Dui.Create('ui/screen.html')
            local early, why = pcall(page.SetFocus, page, true, true)
            page:AddQuad('front', { position = Vector3(0, 0, 0), width = 2, height = 1 })
            local before = page:HasFocus()
            page:SetFocus(true, true)
            while not page:HasFocus() do Thread.Wait(0) end
            page:SetFocus(false)
            while page:HasFocus() do Thread.Wait(0) end
            page:Delete()
            local late, gone = pcall(page.SetFocus, page, true)
            return early, tostring(why), before, late, tostring(gone)
        end)
        Thread.Create(function() Results = { Screen:Run(1):Await() } end)
        "#,
    );
    world.frames(4);
    // The framework says which DUI has it: first another one, then this.
    for focus in [Some(9), Some(9), Some(1), Some(1), None, None] {
        world.frame(Keys {
            focus,
            ..Keys::default()
        });
    }
    world.frames(6);
    let results: Vec<mlua::Value> = world
        .global::<Option<mlua::Table>>("Results")
        .unwrap_or_else(|| panic!("it did not end: {:?} {:?}", world.logs, world.pages))
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .unwrap();
    let shown: Vec<String> = results.iter().map(|value| format!("{value:?}")).collect();
    assert_eq!(shown.len(), 5, "{shown:?} {:?}", world.logs);
    assert!(
        shown[0] == "Boolean(false)" && shown[1].contains("dui:AddQuad"),
        "{shown:?}"
    );
    assert_eq!(shown[2], "Boolean(false)");
    assert!(
        shown[3] == "Boolean(false)" && shown[4].contains("was deleted"),
        "{shown:?}"
    );
    let asked: Vec<&Page> = world
        .pages
        .iter()
        .filter(|page| matches!(page, Page::DuiFocus { .. }))
        .collect();
    let word = |focus, cursor| Page::DuiFocus {
        id: 1,
        focus,
        cursor,
    };
    assert_eq!(asked, [&word(true, true), &word(false, false)]);
}
