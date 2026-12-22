-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The server side, and the in-game function it runs in every player's game.
--
--   Dui.Create(page, options)    load one of the manifest's `dui_pages` into a picture
--   dui:AddQuad(name, options)   show that picture on a flat rectangle in the world
--   dui:Send(data)               a message for the page (its Nui.onMessage gets it)
--
-- Try it: `ensure world-clock`, join, and look west from the spawn: the sign stands 8 m away.

-- Where the sign stands (its centre), which way its page faces, and its size in metres.
local SIGN = Vector3(-998.0, -2700.0, 22.5)
local FACING_EAST = Vector3(0.0, 0.0, -90.0)
local WIDTH, HEIGHT = 4.0, 2.0

-- Runs in the player's game. The sign goes when the function ends or the resource stops.
local Clock = InGameFunction(function(sign, facing, width, height)
    -- 512 by 256 pixels: the same proportions as the 4 by 2 m sign.
    local clock = Dui.Create('ui/clock.html', { width = 512, height = 256 })
    clock:AddQuad('sign', { position = sign, rotation = facing, width = width, height = height })
    while true do
        clock:Send({
            hours = Native.Clock.GET_CLOCK_HOURS(),
            minutes = Native.Clock.GET_CLOCK_MINUTES(),
        })
        Thread.Wait(1000)
    end
end)

Clock:RunForAll(SIGN, FACING_EAST, WIDTH, HEIGHT)
