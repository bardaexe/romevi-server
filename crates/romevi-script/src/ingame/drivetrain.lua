-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

-- Drivetrain inside an in-game function: a car's engine speed and gears as this player's game
-- has them this frame, for a speedometer. Runs after ingame/api.lua.
--
-- The game's primitive (ingame/game/drivetrain.rs): drivetrainRead(guid) -> { rpm, gear,
-- nextGear, gears } or nil; it raises past a few vehicles a frame. The game checks the vehicle.
local api, P = ...
local tostring = tostring

local Drivetrain = api.Group('Drivetrain')

Drivetrain:Function('Read', function(vehicle)
    local guid = P.guidOf(vehicle)
    if guid == nil then
        api.Fail("Drivetrain.Read: argument 1 (vehicle) must be a vehicle's handle, as the natives give it, not %s",
            tostring(vehicle))
    end
    local read = P.drivetrainRead(guid)
    if read == nil then return nil end
    return { rpm = read.rpm, gear = read.gear, nextGear = read.nextGear, gears = read.gears }
end)
