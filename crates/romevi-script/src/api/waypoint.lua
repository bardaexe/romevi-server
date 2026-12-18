-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- player:SetWaypoint and player:ClearWaypoint: the player's own map waypoint, the one a click on
-- the pause map sets, so the game draws its GPS route there. Both run a native in the player's
-- game through `player.Native` (natives.lua), so a call to a player whose game is still getting
-- ready arrives once it is.
local api = ...

local Player = api.Extend('Player')

-- How far from the map's centre a waypoint may be, in metres (the world's own bound, as for map
-- placements in map.lua).
local MAP_EXTENT = 30000
-- The last argument of `_SET_NEW_WAYPOINT_AT_COORD`: what it does is not known, and 0 is the
-- value the game's own callers pass. Needs checking in the game.
local WAYPOINT_FLAGS = 0

-- The waypoint's position, checked before anything is sent: a Vector3, `{ x = .., y = .., z = .. }`
-- or `{ x, y, z }`, every part a finite number on the map.
local function position(where, value)
    if type(value) == 'table' and not api.ClassOf(value) and type(value[1]) == 'number' then
        value = { x = value[1], y = value[2], z = value[3] }
    end
    local at = api.AsVector(3, where, 1, value, 'position')
    for _, part in ipairs({ at.x, at.y, at.z }) do
        if part ~= part or part < -MAP_EXTENT or part > MAP_EXTENT then
            api.Fail('%s: the position must be on the map, within %d m of its centre', where, MAP_EXTENT)
        end
    end
    return at
end

Player:Method('SetWaypoint', function(self, at)
    local where = 'player:SetWaypoint'
    at = position(where, at)
    self.Native.Task._SET_NEW_WAYPOINT_AT_COORD(at.x + 0.0, at.y + 0.0, at.z + 0.0, WAYPOINT_FLAGS)
end)

Player:Method('ClearWaypoint', function(self)
    self.Native.Hud.SET_WAYPOINT_OFF()
end)
