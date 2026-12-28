-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- `player.SkyCamera` (PlayerSkyCamera, 3.51): the camera over the map that a join comes down with, in a
-- resource's hands: up, on to another place, down where the player is; and the hooks of `SkyCamera`.
-- The server keeps who holds it (P.skyRise and the rest) and the player out of harm meanwhile; the
-- promises are loadingscreen.lua's.
local api, P = ...
local pairs = pairs

local SkyCamera = api.Group('SkyCamera')
local PlayerSkyCamera = api.Class('PlayerSkyCamera', { var = 'skyCamera' })
local target = api.SkyPlayer
api.SkyPart(PlayerSkyCamera, 'SkyCamera')

local MIN_LIMIT, MAX_LIMIT = 1, 900
-- As far from the map's centre as a place may be (player.lua has the same).
local MAP = 30000
-- The bounds of the options (romevi_session::sky has the same).
local BOUNDS = {
    height = { 50, 1500 },
    angle = { 30, 90 },
    seconds = { 0.5, 30 },
    heading = { -360, 360 },
}

-- The place in argument `index`; none when it is nil.
local function at(where, index, value)
    if value == nil then return nil end
    if api.Is(value, 'Vector4') then value = value:ToVector3() end
    local position = api.AsVector(3, where, index, value, 'position')
    local place = { position.x, position.y, position.z }
    for i = 1, 3 do
        if not (place[i] >= -MAP and place[i] <= MAP) then
            api.Fail('%s: the position must be on the map, within %d m of its centre', where, MAP)
        end
    end
    return place
end

-- The options `allowed` names, checked, and the hold's limit.
local function options(where, value, allowed)
    value = api.Arg(where, allowed.index, value, 'table?', 'options') or {}
    local out = {}
    for key, option in pairs(value) do
        if not allowed[key] or key == 'index' then
            local names = {}
            for name in pairs(allowed) do if name ~= 'index' then names[#names + 1] = name end end
            api.Unknown('A sky camera option', key, names)
        end
        local bounds = BOUNDS[key]
        if bounds then out[key] = api.SkyNumber(where, allowed.index, key, option, bounds[1], bounds[2]) end
    end
    return out, api.SkyNumber(where, allowed.index, 'limit', value.limit, MIN_LIMIT, MAX_LIMIT), value.position
end

local RISE = { index = 1, position = true, height = true, angle = true, heading = true, seconds = true, limit = true }
local MOVE = { index = 2, height = true, angle = true, heading = true, seconds = true }
local LAND = { index = 2, seconds = true }

PlayerSkyCamera:Method('Rise', function(self, value)
    local where = 'skyCamera:Rise'
    local id, here = target(self)
    local over, limit, position = options(where, value, RISE)
    over.at = at(where, 1, position)
    if not here then return api.SkyPromise(where, nil, 'gone') end
    return api.SkyPromise(where, P.skyRise(id, over, limit))
end)

PlayerSkyCamera:Method('MoveTo', function(self, position, value)
    local where = 'skyCamera:MoveTo'
    local id, here = target(self)
    if position == nil then api.Fail('%s: argument 1 (position) must be a Vector3', where) end
    local place = at(where, 1, position)
    local over = options(where, value, MOVE)
    over.at = place
    if not here then return api.SkyPromise(where, nil, 'gone') end
    return api.SkyPromise(where, P.skyMove(id, over))
end)

PlayerSkyCamera:Method('Land', function(self, position, value)
    local where = 'skyCamera:Land'
    local id, here = target(self)
    local place = at(where, 1, position)
    local over = options(where, value, LAND)
    if not here then return api.SkyPromise(where, nil, 'gone') end
    local token, why = P.skyLand(id, place, over.seconds)
    -- Only once the camera is on its way: a refused call moves nobody.
    if token and place then P.teleportPlayer(id, place[1], place[2], place[3]) end
    return api.SkyPromise(where, token, why)
end)

PlayerSkyCamera:Method('GetState', function(self)
    local id, here = target(self)
    if not here then return nil end
    local _, stage = P.skyTold(id)
    return stage
end)

PlayerSkyCamera:Method('Release', function(self)
    local id, here = target(self)
    if not here then return false, 'gone' end
    return P.skyRelease(id)
end)

PlayerSkyCamera:Method('IsSupported', function(self)
    local id, here = target(self)
    if not here then return false end
    local _, camera = P.skySupport(id)
    return camera == true
end)

SkyCamera:Hook('OnUp', { from = api.SkyHookPlayer })
SkyCamera:Hook('OnLanded', { from = api.SkyHookPlayer })
