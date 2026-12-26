-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

-- MapProp inside an in-game function: the map's own props near a place, found by their model in
-- this player's game (a cash machine, a vending machine, a payphone). Runs after ingame/api.lua.
--
-- The game's primitive (ingame/game/map_props.rs): mapPropsNear(x, y, z, radius, models) -> a
-- list of { model, position = {x, y, z}, rotation = {pitch, roll, heading} or nil, distance },
-- nearest first; it raises past once a frame. The game checks the bounds again.
local api, P = ...
local type, ipairs, tostring, mathtype = type, ipairs, tostring, math.type

local MapProp = api.Group('MapProp')

-- The widest search, in metres, and the most models one search names.
local MOST_RADIUS = 50
local MOST_MODELS = 16

local function model(where, value)
    if type(value) == 'string' and value ~= '' then return P.modelKey(value) end
    if mathtype(value) == 'integer' and value ~= 0 then return value end
    api.Fail("%s: argument 3 (models) must be a model's name or its 64-bit key, or a list of them, not %s",
        where, type(value) == 'string' and "''" or tostring(value))
end

local function models(where, value)
    if type(value) ~= 'table' then return { model(where, value) } end
    local keys = {}
    for _, each in ipairs(value) do keys[#keys + 1] = model(where, each) end
    if #keys == 0 or #keys > MOST_MODELS then
        api.Fail('%s: argument 3 (models) must list 1 to %d models', where, MOST_MODELS)
    end
    return keys
end

local function vector(numbers)
    if numbers == nil then return nil end
    return api.Vector(3, numbers[1], numbers[2], numbers[3])
end

MapProp:Function('FindNear', function(position, radius, wanted)
    local where = 'MapProp.FindNear'
    local at = api.AsVector(3, where, 1, position, 'position')
    radius = api.Arg(where, 2, radius, 'number', 'radius')
    if not (radius > 0 and radius <= MOST_RADIUS) then
        api.Fail('%s: argument 2 (radius) must be more than 0 and at most %d metres', where,
            MOST_RADIUS)
    end
    local keys = models(where, wanted)
    local props = {}
    for _, found in ipairs(P.mapPropsNear(at.x, at.y, at.z, radius, keys)) do
        props[#props + 1] = {
            model = found.model,
            position = vector(found.position),
            rotation = vector(found.rotation),
            distance = found.distance,
        }
    end
    return props
end)
