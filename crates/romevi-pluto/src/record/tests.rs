// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use mlua::{HookTriggers, MultiValue, VmState};
use std::sync::{Arc, atomic::AtomicUsize};

const ROOMY: Limits = Limits {
    functions: 100,
    nodes: 100,
    depth: 50,
};

/// A state whose instructions are counted, as a resource's are.
fn counted() -> (Lua, Arc<AtomicUsize>) {
    let libs = mlua::StdLib::COROUTINE | mlua::StdLib::TABLE;
    let lua = Lua::new_with(libs, mlua::LuaOptions::new()).unwrap();
    let steps = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&steps);
    lua.set_global_hook(
        HookTriggers::new().every_nth_instruction(100),
        move |_, _| {
            counter.fetch_add(1, Ordering::Relaxed);
            Ok(VmState::Continue)
        },
    )
    .unwrap();
    (lua, steps)
}

fn thread(lua: &Lua, source: &str) -> Thread {
    let chunk = lua.load(source).set_name("@bank/main.lua");
    lua.create_thread(chunk.into_function().unwrap()).unwrap()
}

fn resume(recorder: &Recorder, lua: &Lua, thread: &Thread) -> mlua::Result<MultiValue> {
    recorder.run(lua, thread, || thread.resume::<MultiValue>(()))
}

/// Every place of the tree as `outer/inner calls`, a whole file as `main`.
fn paths(recorded: &Recorded) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for node in &recorded.nodes {
        let function = &recorded.functions[node.function as usize];
        let name = if function.line == 0 {
            "main"
        } else {
            &function.name
        };
        let path = match node.parent {
            Some(parent) => {
                let parent = &paths[parent as usize];
                format!("{}/{name}", parent.split(' ').next().unwrap())
            }
            None => name.to_owned(),
        };
        paths.push(format!("{path} {}", node.calls));
    }
    paths
}

#[test]
fn calls_are_counted_where_they_are_made() {
    let (lua, _) = counted();
    let recorder = Recorder::default();
    recorder.start(ROOMY);
    let main = thread(
        &lua,
        "local function inner() return 1 end\n\
         local function outer() inner() inner() end\n\
         outer()\n\
         inner()\n\
         for _ = 1, 3 do outer() end",
    );
    resume(&recorder, &lua, &main).unwrap();
    let recorded = recorder.stop().unwrap();
    assert_eq!(
        paths(&recorded),
        [
            "main 1",
            "main/outer 4",
            "main/outer/inner 8",
            "main/inner 1"
        ]
    );
    let outer = &recorded.functions[1];
    assert_eq!((outer.source.as_str(), outer.line), ("@bank/main.lua", 2));
    assert!(!recorded.cut);
    assert!(recorder.stop().is_none(), "it ended");
}

#[test]
fn a_thread_that_waited_before_the_recording_is_known_by_its_whole_stack() {
    let (lua, _) = counted();
    let recorder = Recorder::default();
    let main = thread(
        &lua,
        "local function work() end\n\
         local function loop() while true do coroutine.yield() work() end end\n\
         loop()",
    );
    resume(&recorder, &lua, &main).unwrap();
    recorder.start(ROOMY);
    resume(&recorder, &lua, &main).unwrap();
    resume(&recorder, &lua, &main).unwrap();
    // `loop` began before; `yield` once ran before, and is called twice since.
    assert_eq!(
        paths(&recorder.stop().unwrap()),
        [
            "main 0",
            "main/loop 0",
            "main/loop/yield 2",
            "main/loop/work 2"
        ]
    );
}

#[test]
fn errors_and_tail_calls_leave_the_stack_right() {
    let (lua, _) = counted();
    let recorder = Recorder::default();
    recorder.start(ROOMY);
    let main = thread(
        &lua,
        "local function fails() error('no') end\n\
         local function deep() fails() end\n\
         local function last() end\n\
         local function tail() return last() end\n\
         pcall(deep)\n\
         last()\n\
         tail()\n\
         last()",
    );
    resume(&recorder, &lua, &main).unwrap();
    assert_eq!(
        paths(&recorder.stop().unwrap()),
        [
            "main 1",
            "main/pcall 1",
            "main/pcall/ 1",
            "main/pcall//fails 1",
            "main/pcall//fails/error 1",
            "main/last 3",
            "main/tail 1",
        ]
    );
}

#[test]
fn a_coroutine_of_a_script_hangs_from_what_resumed_it() {
    let (lua, _) = counted();
    let recorder = Recorder::default();
    recorder.start(ROOMY);
    let main = thread(
        &lua,
        "local function step() end\n\
         local co = coroutine.create(function() step() coroutine.yield() step() end)\n\
         coroutine.resume(co)\n\
         coroutine.resume(co)\n\
         step()",
    );
    resume(&recorder, &lua, &main).unwrap();
    let paths = paths(&recorder.stop().unwrap());
    assert!(paths.contains(&"main/resume 2".to_owned()), "{paths:?}");
    assert!(
        paths.contains(&"main/resume//step 2".to_owned()),
        "{paths:?}"
    );
    assert!(paths.contains(&"main/step 1".to_owned()), "{paths:?}");
}

#[test]
fn the_instruction_limit_holds_during_a_recording_and_after() {
    let (lua, steps) = counted();
    let recorder = Recorder::default();
    let work = "for _ = 1, 10000 do end coroutine.yield() for _ = 1, 10000 do end";
    let plain = thread(&lua, work);
    resume(&recorder, &lua, &plain).unwrap();
    let each = steps.swap(0, Ordering::Relaxed);
    assert!(each > 0);
    recorder.start(ROOMY);
    let recorded = thread(&lua, work);
    resume(&recorder, &lua, &recorded).unwrap();
    assert_eq!(steps.swap(0, Ordering::Relaxed), each);
    recorder.stop().unwrap();
    resume(&recorder, &lua, &recorded).unwrap();
    assert!(steps.load(Ordering::Relaxed) >= each, "counted after it");
}

#[test]
fn a_coroutine_left_from_a_recording_loses_its_hook() {
    let (lua, _) = counted();
    let recorder = Recorder::default();
    recorder.start(ROOMY);
    let main = thread(
        &lua,
        "local function step() end\n\
         local co = coroutine.wrap(function() while true do step() coroutine.yield() end end)\n\
         while true do co() coroutine.yield() end",
    );
    resume(&recorder, &lua, &main).unwrap();
    recorder.stop().unwrap();
    resume(&recorder, &lua, &main).unwrap();
    // A second recording starts from nothing.
    recorder.start(ROOMY);
    resume(&recorder, &lua, &main).unwrap();
    let main_calls = recorder.stop().unwrap().nodes[0].calls;
    assert_eq!(main_calls, 0, "it began before");
}

#[test]
fn a_function_first_called_without_a_name_takes_the_first_it_is_given() {
    let (lua, _) = counted();
    let recorder = Recorder::default();
    recorder.start(ROOMY);
    let source = "local function pay() end\nlocal list = { pay }\nlist[1]() pay() pay()";
    resume(&recorder, &lua, &thread(&lua, source)).unwrap();
    let recorded = recorder.stop().unwrap();
    assert_eq!(paths(&recorded), ["main 1", "main/pay 3"]);
}

#[test]
fn two_states_within_one_another_are_kept_apart() {
    let (outer, _) = counted();
    let (inner, _) = counted();
    let (first, second) = (Recorder::default(), Arc::new(Recorder::default()));
    first.start(ROOMY);
    second.start(ROOMY);
    let recorder = Arc::clone(&second);
    let export = outer
        .create_function(move |_, ()| {
            let called = thread(&inner, "local function answer() end answer()");
            resume(&recorder, &inner, &called).map(drop)
        })
        .unwrap();
    outer.globals().set("ask", export).unwrap();
    let main = thread(&outer, "local function own() end ask() own()");
    resume(&first, &outer, &main).unwrap();
    assert_eq!(
        paths(&first.stop().unwrap()),
        ["main 1", "main/ask 1", "main/own 1"]
    );
    assert_eq!(paths(&second.stop().unwrap()), ["main 1", "main/answer 1"]);
}

#[test]
fn a_recording_never_grows_past_its_limits() {
    let (lua, _) = counted();
    let recorder = Recorder::default();
    recorder.start(Limits {
        functions: 100,
        nodes: 5,
        depth: 50,
    });
    let deep = "local function down(n) if n > 0 then down(n - 1) end return n end\n\
                down(200) down(1)";
    resume(&recorder, &lua, &thread(&lua, deep)).unwrap();
    let recorded = recorder.stop().unwrap();
    assert_eq!(recorded.nodes.len(), 5);
    assert!(recorded.cut);
    recorder.start(Limits {
        functions: 100,
        nodes: 1000,
        depth: 10,
    });
    resume(&recorder, &lua, &thread(&lua, deep)).unwrap();
    let recorded = recorder.stop().unwrap();
    assert_eq!(recorded.nodes.len(), 10);
    assert_eq!(recorded.nodes[1].calls, 2, "right again after the depth");
    assert!(recorded.cut);
}
