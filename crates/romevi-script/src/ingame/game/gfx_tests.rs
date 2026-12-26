// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Game movies shown from an in-game function: what `Gfx` asks of the game, its errors and
//! limits, and the movies going with their run.

use super::*;
use romevi_session::gfx::{calls, limits};

/// How often the fake game says that the files of `hud/late.gfx` have not come.
const LATE: usize = 3;

/// The fake game's answer to a movie call: a movie holds what was set in it, and answers a call
/// with its path. Every call is written down in `movies`.
pub(super) fn answer(
    movies: &mut Vec<(u64, Vec<serde_json::Value>)>,
    which: u64,
    args: Vec<serde_json::Value>,
) -> Result<Vec<serde_json::Value>, String> {
    if which == calls::CREATE && args.get(1) == Some(&json!("hud/none.gfx")) {
        return Err("the resource has no game movie hud/none.gfx".into());
    }
    // Its file comes late: not there the first times it is asked for.
    if which == calls::CREATE && args.get(1) == Some(&json!("hud/late.gfx")) {
        let asked = movies.iter().filter(|(_, given)| given == &[json!("late")]);
        if asked.count() < LATE {
            movies.push((which, vec![json!("late")]));
            return Ok(vec![json!(false)]);
        }
    }
    let answer = match which {
        calls::GET => movies
            .iter()
            .rev()
            .find(|(set, given)| *set == calls::SET && given[..2] == args[..2])
            .map(|(_, given)| vec![given[2].clone()])
            .unwrap_or_default(),
        calls::CALL => vec![args[1].clone()],
        _ => vec![],
    };
    movies.push((which, args));
    Ok(answer)
}

/// The game movie calls the fake game took, by call number.
fn movie_calls(world: &World) -> Vec<(u64, Vec<serde_json::Value>)> {
    world.natives.movies.lock().unwrap().clone()
}

fn results(world: &World) -> Vec<String> {
    world
        .global::<mlua::Table>("Results")
        .sequence_values::<mlua::Value>()
        .map(|value| format!("{:?}", value.unwrap()))
        .collect()
}

#[test]
fn a_movie_is_made_driven_read_and_deleted_and_goes_with_its_run() {
    let mut world = World::new(
        r#"
        local Hud = InGameFunction(function()
            local speed = Gfx.Create('hud/speed.gfx', { x = 0.8, y = 0.85, width = 0.18, height = 0.12 })
            speed:Set('speed.text', '88')
            local read = speed:Get('speed.text')
            local answered = speed:Call('needle.gotoAndStop', 42)
            speed:Place({ x = 0.1 })
            speed:Show(false)
            local other = Gfx.Create('hud/map.gfx')
            local deleted, again = other:Delete(), other:Delete()
            local ok, why = pcall(function() other:Set('a', 1) end)
            Thread.Wait(0)
            return speed.Id, read, answered, speed.Shown, deleted, again, why
        end)
        Thread.Create(function() Results = { Hud:Run(1):Await() } end)
        "#,
    );
    world.frames(4);
    let shown = results(&world);
    assert_eq!(shown.len(), 7, "{shown:?} {:?}", world.logs);
    assert!(
        shown[1].contains("88") && shown[2].contains("needle.gotoAndStop"),
        "{shown:?}"
    );
    assert!(shown[6].contains("was deleted"), "{shown:?}");
    let calls_made: Vec<u64> = movie_calls(&world)
        .iter()
        .map(|(which, _)| *which)
        .collect();
    assert_eq!(
        calls_made,
        [
            calls::CREATE,
            calls::SET,
            calls::GET,
            calls::CALL,
            calls::PLACE,
            calls::SHOW,
            calls::CREATE,
            calls::DELETE,
            // The run ended: its movie went with it.
            calls::DELETE,
        ]
    );
    let made = &movie_calls(&world)[0].1;
    assert_eq!(made[..2], [json!(1), json!("hud/speed.gfx")]);
    // Place keeps what was not given.
    let placed = &movie_calls(&world)[4].1;
    assert_eq!(placed[1], json!(0.1));
    assert_eq!(placed[2], json!(0.85));
    assert_eq!(movie_calls(&world)[8].1, [json!(1)]);
}

#[test]
fn create_waits_for_the_resource_s_files() {
    let mut world = World::new(
        r#"
        local Hud = InGameFunction(function()
            local late = Gfx.Create('hud/late.gfx')
            late:Set('speed.text', '88')
            return late.File, late:Get('speed.text')
        end)
        Thread.Create(function() Results = { Hud:Run(1):Await() } end)
        "#,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while movie_calls(&world).len() < LATE + 4 && std::time::Instant::now() < deadline {
        world.frames(1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    world.frames(4);
    let shown = results(&world);
    assert!(
        shown.len() == 2 && shown[0].contains("hud/late.gfx") && shown[1].contains("88"),
        "{shown:?} {:?}",
        world.logs
    );
    let made: Vec<u64> = movie_calls(&world)
        .iter()
        .map(|(which, _)| *which)
        .collect();
    let mut expected = vec![calls::CREATE; LATE + 1];
    expected.extend([calls::SET, calls::GET, calls::DELETE]);
    assert_eq!(made, expected);
}

#[test]
fn bad_movies_paths_values_and_too_many_are_refused() {
    let mut world = World::new(&format!(
        r#"
        local Bad = InGameFunction(function()
            local errors = {{}}
            local function try(f) local ok, why = pcall(f); errors[#errors + 1] = tostring(why) end
            try(function() Gfx.Create('hud/speed.png') end)
            try(function() Gfx.Create('hud/none.gfx') end)
            try(function() Gfx.Create('hud/speed.gfx', {{ x = 2 }}) end)
            try(function() Gfx.Create('hud/speed.gfx', {{ colour = 1 }}) end)
            local movie = Gfx.Create('hud/speed.gfx')
            try(function() movie:Set('a b', 1) end)
            try(function() movie:Set('a', {{ 1 }}) end)
            try(function() movie:Set('a', string.rep('x', {text})) end)
            try(function() movie:Call('a', 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11) end)
            for _ = 2, {per_run} do Gfx.Create('hud/speed.gfx') end
            try(function() Gfx.Create('hud/speed.gfx') end)
            return table.unpack(errors)
        end)
        Thread.Create(function() Results = {{ Bad:Run(1):Await() }} end)
        "#,
        text = limits::MAX_TEXT + 1,
        per_run = limits::PER_RUN,
    ));
    world.frames(4);
    let shown = results(&world);
    let expected = [
        "ends in .gfx or .swf",
        "no game movie hud/none.gfx",
        "parts of the screen",
        "colour",
        "is not a path",
        "not tables",
        "at most 1024 bytes",
        "at most 10 arguments",
        "a run shows at most",
    ];
    assert_eq!(shown.len(), expected.len(), "{shown:?} {:?}", world.logs);
    for (said, wanted) in shown.iter().zip(expected) {
        assert!(said.contains(wanted), "{said} should say {wanted}");
    }
}
