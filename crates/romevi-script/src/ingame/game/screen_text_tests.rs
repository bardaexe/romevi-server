// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Text on the screen from an in-game function: what `ScreenText` hands the game, and the
//! mistakes it raises before the game is asked.

use super::*;

/// The game's text calls the fake game noted, in order.
fn text_calls(world: &World) -> Vec<(String, Vec<serde_json::Value>)> {
    world
        .natives
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name.starts_with("screen_text"))
        .cloned()
        .collect()
}

#[test]
fn a_text_is_set_measured_and_removed_through_the_game() {
    let mut world = World::new(
        r#"
        local Hud = InGameFunction(function()
            local set = ScreenText.Set('speed', '80 km/h', {
                x = 0.95, y = 0.9, size = 40, font = 'condensed', align = 'right',
                colour = { 255, 200, 0 }, outline = true,
            })
            local plain = ScreenText.Set('hint', 'Hello')
            local width = ScreenText.GetWidth('Hello', { size = 40 })
            return set, plain, width, ScreenText.Remove('speed'), ScreenText.RemoveAll()
        end)
        Thread.Create(function() Results = { Hud:Run(1):Await() } end)
        "#,
    );
    world.frames(4);
    let results: Vec<mlua::Value> = world
        .global::<mlua::Table>("Results")
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .unwrap();
    assert_eq!(results.len(), 5, "{:?}", world.logs);
    assert_eq!(results[2].as_f64(), Some(0.25));
    let calls = text_calls(&world);
    assert_eq!(calls.len(), 5);
    assert_eq!(calls[0].0, "screen_text 1");
    assert_eq!(calls[0].1[..2], [json!("speed"), json!("80 km/h")]);
    let options = &calls[0].1[2];
    assert_eq!(options["font"], json!("condensed"));
    assert_eq!(options["align"], json!("right"));
    assert_eq!(options["colour"], json!([255, 200, 0]));
    assert_eq!(options["outline"], json!(true));
    assert_eq!(calls[1].1, [json!("hint"), json!("Hello"), json!(null)]);
    assert_eq!(calls[2].0, "screen_text 4");
    assert_eq!(calls[3].1, [json!("speed")]);
    assert_eq!(calls[4], ("screen_text 3".to_owned(), vec![]));
}

#[test]
fn a_bad_option_name_or_text_raises_before_the_game_is_asked() {
    let mut world = World::new(
        r#"
        local Try = InGameFunction(function()
            local why = {}
            for _, case in ipairs({
                function() ScreenText.Set('a', 'x', { x = 2 }) end,
                function() ScreenText.Set('a', 'x', { size = 1 }) end,
                function() ScreenText.Set('a', 'x', { font = 'comic' }) end,
                function() ScreenText.Set('a', 'x', { colour = { 300, 0, 0 } }) end,
                function() ScreenText.Set('a', 'x', { align = 'center' }) end,
                function() ScreenText.Set('a', 'x', { shadow = 1 }) end,
                function() ScreenText.Set('a', 'x', { colur = { 1, 2, 3 } }) end,
                function() ScreenText.Set('', 'x') end,
                function() ScreenText.Set('a', '') end,
                function() ScreenText.Set('a', string.rep('x', 513)) end,
            }) do
                local ok, message = pcall(case)
                why[#why + 1] = ok and 'ok' or message
            end
            return why
        end)
        Thread.Create(function() Results = Try:Run(1):Await() end)
        "#,
    );
    world.frames(4);
    let results: Vec<String> = world
        .global::<mlua::Table>("Results")
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .unwrap();
    assert_eq!(results.len(), 10, "{:?}", world.logs);
    for (result, part) in results.iter().zip([
        "options.x",
        "options.size",
        "options.font",
        "options.colour",
        "options.align",
        "shadow",
        "Did you mean 'colour'",
        "name",
        "text",
        "text",
    ]) {
        assert!(
            result.contains("ScreenText.Set") && result.contains(part),
            "{result}"
        );
    }
    assert!(text_calls(&world).is_empty(), "the game was never asked");
}
