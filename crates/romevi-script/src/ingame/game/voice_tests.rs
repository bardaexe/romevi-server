// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who talks in the player's game, read by an in-game function: what `Voice.IsLocalTalking` and
//! `Voice.GetLocalTalking` ask the game, what they answer, and what they answer without voice.

use super::*;

/// An in-game function that reads both, its results in the server's `Results`.
const READS: &str = r#"
    local Read = InGameFunction(function()
        local ok, why = pcall(Voice.IsLocalTalking, 'someone')
        return {
            heard = Voice.IsLocalTalking(4),
            unheard = Voice.IsLocalTalking(5),
            me = Voice.IsLocalTalking(),
            talking = Voice.GetLocalTalking(),
            count = #Voice.GetLocalTalking(),
            raised = not ok,
            why = tostring(why),
        }
    end)
    Thread.Create(function() Results = Read:Run(1):Await() end)
"#;

/// The game's voice calls the fake game noted, in order.
fn voice_calls(world: &World) -> Vec<(String, Vec<serde_json::Value>)> {
    world
        .natives
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name.starts_with("voice"))
        .cloned()
        .collect()
}

#[test]
fn an_in_game_function_reads_who_talks_in_its_game() {
    let mut world = World::new(READS);
    *world.natives.voice.lock().unwrap() = Some((vec![4, 9], true));
    world.frames(4);
    let results = world.global::<mlua::Table>("Results");
    assert!(results.get::<bool>("heard").unwrap(), "{:?}", world.logs);
    assert!(!results.get::<bool>("unheard").unwrap());
    assert!(results.get::<bool>("me").unwrap());
    let talking: Vec<i64> = results
        .get::<mlua::Table>("talking")
        .unwrap()
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .unwrap();
    assert_eq!(talking, [4, 9]);
    assert!(results.get::<bool>("raised").unwrap());
    let why = results.get::<String>("why").unwrap();
    assert!(why.contains("Voice.IsLocalTalking"), "{why}");
    let calls = voice_calls(&world);
    assert_eq!(calls[0], ("voice 5".to_owned(), vec![json!(4)]));
    assert_eq!(calls[1], ("voice 5".to_owned(), vec![json!(5)]));
    assert_eq!(calls[2], ("voice 5".to_owned(), vec![json!(0)]), "self");
    assert_eq!(calls[3], ("voice 6".to_owned(), vec![json!(0)]));
    assert_eq!(calls.len(), 5, "the string was refused before the game");
}

#[test]
fn without_voice_nobody_talks_and_nothing_raises() {
    let mut world = World::new(READS);
    world.frames(4);
    let results = world.global::<mlua::Table>("Results");
    assert!(!results.get::<bool>("heard").unwrap(), "{:?}", world.logs);
    assert!(!results.get::<bool>("me").unwrap());
    assert_eq!(results.get::<i64>("count").unwrap(), 0);
    assert!(world.errors().is_empty());
}
