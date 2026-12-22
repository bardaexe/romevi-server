-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- The in-game function each player's game runs while they are in a vehicle:
--
--   Gfx.Create(file, options)        show one of the manifest's `gfx_movies` over the game
--   speed:Set('speed.text', text)    the text of the movie's text field named `speed`
--   speed:Call('bar.gotoAndStop', n) send the movie's clip `bar` to frame n
--   speed:Show(shown)                hide or show it
--
-- Try it: `ensure gfx-hud`, join and get in a car.

-- The bar's frames in hud/speed.gfx, and the speed (km/h) that fills it.
local BAR_FRAMES = 30
local FULL_BAR = 200
-- Metres a second in a km/h.
local KMH = 3.6

local Speedometer = InGameFunction(function(frames, full, kmh)
    local speed = Gfx.Create('hud/speed.gfx', { x = 0.78, y = 0.82, width = 0.2, height = 0.09 })
    while true do
        local ped = Native.Player.PLAYER_PED_ID()
        local driving = Native.Ped.IS_PED_IN_ANY_VEHICLE(ped, false, false, false)
        speed:Show(driving)
        if driving then
            local now = math.floor(Native.Entity.GET_ENTITY_SPEED(ped) * kmh)
            speed:Set('speed.text', tostring(now))
            speed:Call('bar.gotoAndStop', math.max(1, math.min(frames, math.ceil(now / full * frames))))
        end
        Thread.Wait(100)
    end
end)

Speedometer:RunForAll(BAR_FRAMES, FULL_BAR, KMH)
