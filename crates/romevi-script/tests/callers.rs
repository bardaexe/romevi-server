// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Resource.GetCaller`: which resource the running thread runs for, in exports, resources'
//! own events and callbacks, and nil elsewhere. Real resources started in a runtime, ticked by
//! hand.
use romevi_script::{Outbound, Runtime};
use romevi_session::resource::{self, cache::CachedResource};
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

/// What `Resource.GetCaller()` gives, printed as a word.
const SAY: &str = "local function caller() return tostring(Resource.GetCaller()) end\n";

const BANK: &str = r#"
Resource.Export('Who', function()
    local before = caller()
    Thread.Wait(50)
    Thread.Create(function() print('bank thread ' .. caller()) end)
    return before .. ' ' .. caller()
end)
Resource.Export('Back', function(fn) return fn() end)
Resource.Export('Mine', function() return caller() end)
Event.On('shop:paid', function() print('bank heard ' .. caller()) end)
Server.OnTick(function() if not ticked then ticked = true print('bank tick ' .. caller()) end end)
print('bank top ' .. caller())
"#;

const SHOP: &str = r#"
local bank = Resource.Import('bank')
Event.On('shop:paid', function() print('shop heard ' .. caller()) end)
Thread.Create(function()
    print('shop who ' .. bank.Who())
    print('shop back ' .. bank.Back(function() return caller() end))
end)
Event.Emit('shop:paid')
"#;

#[test]
fn an_export_an_event_and_a_callback_name_their_caller_and_nothing_else_does() {
    let mut runtime = started(&[
        ("bank", &format!("{SAY}{BANK}")),
        ("shop", &format!("{SAY}{SHOP}")),
    ]);
    // The top level of a script runs for nobody.
    assert_eq!(printed(&mut runtime), ["bank top nil"]);
    for ms in (0..=100).step_by(10) {
        tick(&mut runtime, ms);
    }
    let mut log = printed(&mut runtime);
    log.sort();
    assert_eq!(
        log,
        [
            // A hook of the server runs for nobody.
            "bank heard shop",
            "bank thread nil",
            "bank tick nil",
            // A function shop passed, called back by bank, runs for bank inside shop.
            "shop back bank",
            // An event a resource emitted is heard for it, in itself too.
            "shop heard shop",
            // The export's caller holds after a wait; a thread it made has none.
            "shop who shop shop",
        ]
    );
    clean(&runtime);
}

#[test]
fn its_own_export_through_import_names_itself_and_a_stopped_caller_is_still_named() {
    let mut runtime = started(&[
        (
            "bank",
            &format!(
                "{SAY}{BANK}\nThread.Create(function() print('bank own ' .. Resource.Import('bank').Mine() .. ' then ' .. caller()) end)\nEvent.On('shop:late', function() Thread.Wait(100) print('bank after stop ' .. caller()) end)"
            ),
        ),
        ("shop", &format!("{SAY}Event.Emit('shop:late')")),
    ]);
    tick(&mut runtime, 0);
    let log = printed(&mut runtime);
    assert!(
        log.contains(&"bank own bank then nil".to_owned()),
        "{log:?}"
    );
    // The emitter stops while a handler of its event waits: the handler still knows who it was.
    runtime.stop("shop").unwrap();
    for ms in (10..=150).step_by(10) {
        tick(&mut runtime, ms);
    }
    let log = printed(&mut runtime);
    assert!(log.contains(&"bank after stop shop".to_owned()), "{log:?}");
}
