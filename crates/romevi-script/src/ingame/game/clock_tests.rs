// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Timer.ServerNow` in an in-game function: nil until a frame carries the server's clock, then
//! the frame's value.

use super::*;

/// The server's clock the frames carry once the game has it.
const SERVER_CLOCK: u32 = 123_456;

#[test]
fn the_server_s_clock_is_nil_until_a_frame_carries_it() {
    let mut world = World::new(
        r#"
        local Clock = InGameFunction(function()
            local before = Timer.ServerNow()
            Thread.Wait(0)
            while Timer.ServerNow() == nil do Thread.Wait(0) end
            return before == nil, Timer.ServerNow()
        end)
        Thread.Create(function()
            WasNil, Read = Clock:Run(1):Await()
        end)
        "#,
    );
    world.frames(4);
    assert!(world.errors().is_empty());
    assert_eq!(
        world.global::<Option<bool>>("WasNil"),
        None,
        "still waiting"
    );
    world.game.server_clock(Some(SERVER_CLOCK));
    world.frames(4);
    assert!(world.errors().is_empty(), "{:?}", world.logs);
    assert!(world.global::<bool>("WasNil"));
    assert_eq!(world.global::<i64>("Read"), i64::from(SERVER_CLOCK));
}
