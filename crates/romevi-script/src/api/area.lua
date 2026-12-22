-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Area (3.36): a resource's own place in the world (a sphere, a box, or a polygon between a floor
-- and a ceiling) and who is in it. classes/area.rs keeps the shapes and checks them against the
-- players' accepted positions each time those change; Rust fires 'Area.OnEntered' and
-- 'Area.OnLeft' with (resource, area id, player id), and only the resource that made the area
-- hears them. Nothing reaches a game.
--
-- An area is its resource's: another resource's are not in Get or All. Its private state is
-- { id, shape }, `shape` what GetShape gives back.
local api, P = ...
local type, ipairs, pairs, sort, huge = type, ipairs, pairs, table.sort, math.huge

local Area = api.Class('Area', { var = 'area' })
local mine = {}   -- id -> Area, this resource's

local MAX_SIZE, MAX_CORNERS, MIN_CORNERS = 10000, 64, 3
local MAX_HEADING = 360

local function make(where, wire, shape)
    local id = P.areaCreate(wire)
    if not id then
        api.Fail('%s: this resource has its most areas already (1024); delete some first', where)
    end
    local area = Area:New({ id = id, shape = shape })
    mine[id] = area
    return area
end

local function size(where, index, value, name)
    return api.Number(where, index, value, 0.001, MAX_SIZE, name)
end

-- Only `names` may be in `options`.
local function only(options, names)
    for key in pairs(options or {}) do
        local known = false
        for _, name in ipairs(names) do known = known or key == name end
        if not known then api.Unknown('An area option', key, names) end
    end
end

Area:Function('CreateSphere', function(center, radius)
    local where = 'Area.CreateSphere'
    local x, y, z = api.Position(where, 1, center, 'center')
    radius = size(where, 2, radius, 'radius')
    local shown = { kind = 'sphere', center = api.Vector(3, x, y, z), radius = radius }
    return make(where, { kind = 'sphere', center = { x, y, z }, radius = radius }, shown)
end)

Area:Function('CreateBox', function(center, dimensions, options)
    local where = 'Area.CreateBox'
    local x, y, z = api.Position(where, 1, center, 'center')
    local sides = api.AsVector(3, where, 2, dimensions, 'size')
    local w, l, h = size(where, 2, sides.x, 'size.x'), size(where, 2, sides.y, 'size.y'),
        size(where, 2, sides.z, 'size.z')
    api.Arg(where, 3, options, 'table?', 'options')
    only(options, { 'heading' })
    local heading = 0
    if options and options.heading ~= nil then
        heading = api.Number(where, 3, options.heading, -MAX_HEADING, MAX_HEADING, 'heading')
    end
    local shown = {
        kind = 'box', center = api.Vector(3, x, y, z), size = api.Vector(3, w, l, h), heading = heading,
    }
    return make(where, { kind = 'box', center = { x, y, z }, size = { w, l, h }, heading = heading }, shown)
end)

Area:Function('CreatePolygon', function(corners, options)
    local where = 'Area.CreatePolygon'
    api.Arg(where, 1, corners, 'table', 'corners')
    if #corners < MIN_CORNERS or #corners > MAX_CORNERS then
        api.Fail('%s: argument 1 (corners) must list %d to %d corners, not %d', where, MIN_CORNERS,
            MAX_CORNERS, #corners)
    end
    local wire, shown = {}, {}
    for i, corner in ipairs(corners) do
        local v = api.AsVector(2, where, 1, corner, 'corners[' .. i .. ']')
        wire[i], shown[i] = { v.x, v.y }, api.Vector(2, v.x, v.y)
    end
    api.Arg(where, 2, options, 'table?', 'options')
    only(options, { 'floor', 'ceiling' })
    local floor, ceiling = -huge, huge
    if options and options.floor ~= nil then floor = api.Number(where, 2, options.floor, -huge, huge, 'floor') end
    if options and options.ceiling ~= nil then
        ceiling = api.Number(where, 2, options.ceiling, -huge, huge, 'ceiling')
    end
    if floor > ceiling then
        api.Fail('%s: argument 2 (options) has its floor (%s) above its ceiling (%s)', where, floor, ceiling)
    end
    local shape = { kind = 'polygon', corners = shown, floor = floor, ceiling = ceiling }
    return make(where, { kind = 'polygon', corners = wire, floor = floor, ceiling = ceiling }, shape)
end)

Area:Function('Get', function(id)
    return mine[api.Arg('Area.Get', 1, id, 'integer', 'id')]
end)

Area:Function('All', function()
    local ids = {}
    for id in pairs(mine) do ids[#ids + 1] = id end
    sort(ids)
    local list = {}
    for i, id in ipairs(ids) do list[i] = mine[id] end
    return list
end)

Area:Property('Id', function(self) return api.Data(self).id end)

-- Whether it is still this resource's (not deleted).
local function present(self)
    return mine[api.Data(self).id] == self
end

Area:Method('GetShape', function(self)
    local shape = api.Data(self).shape
    local copy = {}
    for key, value in pairs(shape) do copy[key] = value end
    if shape.corners then
        copy.corners = {}
        for i, corner in ipairs(shape.corners) do copy.corners[i] = corner end
    end
    return copy
end)

Area:Method('Contains', function(self, position)
    local x, y, z = api.Position('area:Contains', 1, position)
    if not present(self) then return false end
    return P.areaContains(api.Data(self).id, x, y, z) == true
end)

Area:Method('GetPlayers', function(self)
    if not present(self) then return {} end
    local list = {}
    for _, id in ipairs(P.areaPlayers(api.Data(self).id) or {}) do
        local player = api.Player(id)
        if player then list[#list + 1] = player end
    end
    return list
end)

Area:Method('HasPlayer', function(self, player)
    local id = api.PlayerId(player)
    if not id then
        api.Fail("area:HasPlayer: argument 1 (player) must be a Player or a player's id, not %s",
            api.ClassOf(player) or type(player))
    end
    if not present(self) then return false end
    for _, inside in ipairs(P.areaPlayers(api.Data(self).id) or {}) do
        if inside == id then return true end
    end
    return false
end)

Area:Method('Delete', function(self)
    if not present(self) then return false end
    local id = api.Data(self).id
    mine[id] = nil
    if api.AreaDeleted then api.AreaDeleted(self) end
    return P.areaDelete(id)
end)

local function crossing(resource, id, player)
    if resource ~= P.name then return end
    local area, who = mine[id], api.Player(player)
    if area == nil or who == nil then return end
    return area, who
end

Area:Hook('OnEntered', { from = crossing })

Area:Hook('OnLeft', { from = crossing })

Area:ToString(function(self)
    local state = api.Data(self)
    return ('Area %d (%s)'):format(state.id, state.shape.kind)
end)
