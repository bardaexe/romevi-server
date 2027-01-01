-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Streets (3.12): the game's own traffic and pedestrians, which each player's game proposes to
-- share. A model kept out is refused for every game; a proposal is put to Streets.OnProposed
-- only while a resource has a handler. A place kept clear is checked here and again on the
-- server, which keeps it, tells every game and gives it back when the resource stops.
local api, P = ...
local type, pairs, ipairs = type, pairs, ipairs

-- The farthest from the map's centre a coordinate may be, in metres.
local MAP = 30000
-- The widest a round place kept clear may be, and the longest side of a box, in metres.
local MAX_RADIUS, MAX_SIDE = 500, 1000
-- The most places the server keeps clear for all resources together.
local MAX_ZONES = 64
-- The longest name of a place, in bytes.
local MAX_NAME = 64

local Streets = api.Group('Streets')

Streets:Function('SetModelAllowed', function(model, allowed)
    local where = 'Streets.SetModelAllowed'
    local key
    if type(model) == 'string' and model ~= '' then
        key = P.modelKey(model)
    elseif math.type(model) == 'integer' and model ~= 0 then
        key = model
    else
        api.Fail("%s: argument 1 (model) must be a model's name or its 64-bit key (Hash.Model(name)), not %s",
            where, model == nil and 'nothing' or tostring(model))
    end
    api.Arg(where, 2, allowed, 'boolean', 'allowed')
    if not P.streetModel then return true end
    return P.streetModel(key, allowed)
end)

Streets:Hook('OnProposed', { asks = true, from = function(id, proposal)
    local player = api.Player(id)
    if not player or type(proposal) ~= 'table' then return end
    local at = proposal.position
    local position
    if type(at) == 'table' and type(at[1]) == 'number' then
        position = api.Vector(3, at[1], at[2], at[3])
    end
    local seat = proposal.seat
    if math.type(seat) ~= 'integer' then seat = nil end
    local parked
    if proposal.kind == 'vehicle' then parked = proposal.parked == true end
    return player, { model = proposal.model, kind = proposal.kind, position = position,
        parked = parked, seat = seat }
end })

-- Places kept clear ------------------------------------------------------------------------------

local ROUND_FIELDS = { 'center', 'radius', 'floor', 'ceiling' }
local BOX_FIELDS = { 'low', 'high' }

local function zoneName(where, value)
    api.Arg(where, 1, value, 'string', 'name')
    if #value < 1 or #value > MAX_NAME then
        api.Fail('%s: argument 1 (name) must be 1 to %d bytes, not %d', where, MAX_NAME, #value)
    end
    return value
end

local function only(zone, names)
    for key in pairs(zone) do
        local known = false
        for _, name in ipairs(names) do known = known or key == name end
        if not known then api.Unknown('A clear zone', key, names) end
    end
end

-- A point of the zone as the wire has it, each number on the map.
local function point(where, value, name)
    local given = api.AsVector(3, where, 2, value, name)
    local numbers = { given.x, given.y, given.z }
    for _, n in ipairs(numbers) do
        if n ~= n or n < -MAP or n > MAP then
            api.Fail('%s: argument 2 (zone) has its %s off the map (within %d m of its centre)',
                where, name, MAP)
        end
    end
    return numbers
end

local function height(where, zone, name)
    if zone[name] == nil then return nil end
    return api.Number(where, 2, zone[name], -MAP, MAP, name) + 0.0
end

local function roundZone(where, zone)
    only(zone, ROUND_FIELDS)
    local center = point(where, zone.center, 'center')
    local radius = api.Arg(where, 2, zone.radius, 'number', 'radius')
    if radius ~= radius or radius <= 0 or radius > MAX_RADIUS then
        api.Fail('%s: argument 2 (zone) has a radius of more than 0 and at most %d m, not %s',
            where, MAX_RADIUS, tostring(radius))
    end
    local floor, ceiling = height(where, zone, 'floor'), height(where, zone, 'ceiling')
    if floor and ceiling and floor > ceiling then
        api.Fail('%s: argument 2 (zone) has its floor (%s) above its ceiling (%s)', where, floor, ceiling)
    end
    return { shape = 'round', center = center, radius = radius + 0.0, floor = floor, ceiling = ceiling }
end

local function boxZone(where, zone)
    only(zone, BOX_FIELDS)
    local low, high = point(where, zone.low, 'low'), point(where, zone.high, 'high')
    for axis = 1, 3 do
        local side = high[axis] - low[axis]
        if side <= 0 or side > MAX_SIDE then
            api.Fail('%s: argument 2 (zone) must be more than 0 and at most %d m on each side, from low to high',
                where, MAX_SIDE)
        end
    end
    return { shape = 'box', low = low, high = high }
end

-- The zone as the server takes it: a circle with `center` and `radius`, or a box with `low` and
-- `high`.
local function zoneShape(where, zone)
    api.Arg(where, 2, zone, 'table', 'zone')
    if zone.center ~= nil or zone.radius ~= nil then return roundZone(where, zone) end
    if zone.low ~= nil or zone.high ~= nil then return boxZone(where, zone) end
    api.Fail('%s: argument 2 (zone) must be { center = Vector3, radius = number } or { low = Vector3, high = Vector3 }',
        where)
end

local function server(where)
    if not P.streetClear then api.Fail('%s: places kept clear need the server', where) end
end

Streets:Function('AddClearZone', function(name, zone)
    local where = 'Streets.AddClearZone'
    name = zoneName(where, name)
    local shape = zoneShape(where, zone)
    server(where)
    local had, why = P.streetClear(name, shape)
    if had == nil and why == 'full' then
        api.Fail('%s: the server keeps %d places clear already, for all resources', where, MAX_ZONES)
    elseif had == nil then
        api.Fail('%s: argument 2 (zone) is no place that can be kept clear', where)
    end
    return true
end)

Streets:Function('RemoveClearZone', function(name)
    local where = 'Streets.RemoveClearZone'
    name = zoneName(where, name)
    server(where)
    return P.streetClear(name, nil) == true
end)

local function vector(numbers) return api.Vector(3, numbers[1], numbers[2], numbers[3]) end

Streets:Function('GetClearZones', function()
    server('Streets.GetClearZones')
    local zones = {}
    for name, zone in pairs(P.streetClearZones()) do
        if zone.shape == 'box' then
            zones[name] = { low = vector(zone.low), high = vector(zone.high) }
        else
            zones[name] = { center = vector(zone.center), radius = zone.radius, floor = zone.floor,
                ceiling = zone.ceiling }
        end
    end
    return zones
end)
