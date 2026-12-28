// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The rates a resource sets on what players' games send it (page callbacks, in-game reports), as
//! resources use them: real resources started in a runtime, ticked by hand.
use romevi_script::{Outbound, Runtime, ScriptPlayer};
use romevi_session::resource::{self, cache::CachedResource};
use serde_json::json;
use std::{collections::BTreeMap, time::Duration};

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

fn started(scripts: &[(&str, &str)]) -> Runtime {
    let mut runtime = Runtime::new();
    for (name, script) in scripts {
        runtime.start(&bundle(name, script)).unwrap();
    }
    runtime
}

fn at(id: u64, coords: Option<[f32; 3]>) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("Player{id}"),
        identifier: None,
        coords,
        dead: None,
        admin: false,
        account: None,
        health: None,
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

fn tick(runtime: &mut Runtime, ms: u64) {
    runtime.tick(Duration::from_millis(ms), Duration::from_millis(100));
}

fn clean(runtime: &Runtime) {
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
}

fn replies(out: &[Outbound]) -> Vec<(u64, u16)> {
    out.iter()
        .filter_map(|out| match out {
            Outbound::NuiReply { id, status, .. } => Some((*id, *status)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_callback_past_its_limit_is_refused_before_any_handler() {
    let mut runtime = started(&[(
        "shop",
        r#"
        Nui.SetCallbackLimit('buy', 2, 1000)
        Nui.OnCallback('buy', function(player, data) print('bought') return true end)
        Nui.OnCallback('look', function(player, data) return true end)
        Command.Register('lift', function() Nui.SetCallbackLimit('buy') end)
        local ok, why = pcall(Nui.SetCallbackLimit, 'buy', 0, 1000)
        print(why)
        "#,
    )]);
    assert!(printed(&mut runtime)[0].contains("argument 2 (count) must be 1 to 10000, not 0"));
    runtime.set_players(&[at(3, None), at(4, None)]);
    tick(&mut runtime, 0);
    for call in 1..=3 {
        runtime.nui_callback("shop", "buy", (3, call), &json!(null));
    }
    // Another player, and another callback, count on their own.
    runtime.nui_callback("shop", "buy", (4, 4), &json!(null));
    runtime.nui_callback("shop", "look", (3, 5), &json!(null));
    let out = runtime.drain();
    assert_eq!(
        replies(&out),
        [(1, 200), (2, 200), (3, 429), (4, 200), (5, 200)]
    );
    // A window later, one more fits.
    tick(&mut runtime, 1000);
    runtime.nui_callback("shop", "buy", (3, 6), &json!(null));
    runtime.nui_callback("shop", "buy", (3, 7), &json!(null));
    runtime.nui_callback("shop", "buy", (3, 8), &json!(null));
    assert_eq!(replies(&runtime.drain()), [(6, 200), (7, 200), (8, 429)]);
    runtime.command(0, "lift", true).unwrap();
    runtime.nui_callback("shop", "buy", (3, 9), &json!(null));
    assert_eq!(replies(&runtime.drain()), [(9, 200)]);
    clean(&runtime);
}

#[test]
fn a_callback_that_carries_too_much_is_refused_before_any_handler() {
    let mut runtime = started(&[(
        "shop",
        r#"
        Nui.SetCallbackSize('buy', 10)
        Nui.OnCallback('buy', function(player, data) print('bought') return true end)
        Nui.OnCallback('look', function(player, data) return true end)
        local ok, why = pcall(Nui.SetCallbackSize, 'buy', 0)
        print(why)
        "#,
    )]);
    assert!(printed(&mut runtime)[0].contains("argument 2 (bytes) must be 1 to 262144, not 0"));
    runtime.set_players(&[at(3, None)]);
    tick(&mut runtime, 0);
    runtime.nui_callback("shop", "buy", (3, 1), &json!("12345678"));
    runtime.nui_callback("shop", "buy", (3, 2), &json!("123456789"));
    runtime.nui_callback("shop", "look", (3, 3), &json!("123456789"));
    // One no resource registered reaches no script.
    runtime.nui_callback("shop", "sell", (3, 4), &json!(null));
    let answers = [(1, 200), (2, 413), (3, 200), (4, 404)];
    assert_eq!(replies(&runtime.drain()), answers);
    clean(&runtime);
}

#[test]
fn reports_past_a_runs_limit_are_dropped() {
    let mut runtime = started(&[(
        "speed",
        r#"
        local Speed = InGameFunction(function() Thread.Wait(100000) end)
        Command.Register('go', function()
            local task = Speed:Run(Player.Get(3)):SetReportLimit(2, 1000)
            task:OnReport(function(data) print('report ' .. data) end)
            print(tostring(task))
        end)
        "#,
    )]);
    runtime.set_players(&[at(3, None)]);
    runtime.player_joined(3);
    tick(&mut runtime, 0);
    runtime.command(0, "go", true).unwrap();
    let started = printed(&mut runtime);
    let task: u64 = started[0]
        .strip_prefix("Task ")
        .and_then(|rest| rest.split(' ').next())
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(|| panic!("{started:?}"));
    for speed in 1..=3 {
        runtime.function_report(3, task, &json!(speed));
    }
    tick(&mut runtime, 10);
    assert_eq!(printed(&mut runtime), ["report 1", "report 2"]);
    tick(&mut runtime, 1000);
    runtime.function_report(3, task, &json!(4));
    tick(&mut runtime, 1010);
    assert_eq!(printed(&mut runtime), ["report 4"]);
    clean(&runtime);
}
