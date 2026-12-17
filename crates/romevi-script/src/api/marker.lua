-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Marker: one of the game's own markers drawn in the world at a place (a cylinder, or a
-- chevron), that can tell when a player comes inside it and goes out. The server keeps it
-- (`P.marks`, the server's `marks.rs`): it gives each game the markers its player should see,
-- judges who is inside from the players' positions, and raises Marker.OnEntered and
-- Marker.OnLeft.
--
-- A marker is its resource's: another resource's are not in Get or All, and its hooks hear only
-- its own. It goes when its resource stops. Its private state is { id }.
local api, P = ...
local type, ipairs, pairs, sort = type, ipairs, pairs, table.sort

local Marker = api.Class('Marker', { var = 'marker' })
local mine = {}   -- id -> Marker, this resource's
-- id -> Marker deleted by this resource: the players inside it still leave it (Marker.OnLeft).
local deleted = setmetatable({}, { __mode = 'v' })

local MIN_SIZE, MAX_SIZE = 0.25, 100.0
local SHAPES = { 'cylinder', 'chevron', 'pink_cylinder' }
local COLOURS = { 'red', 'green', 'blue', 'yellow', 'white' }

local function marks(where)
    local found = P.marks
    if not found then api.Fail('%s: markers need the server', where) end
    return found
end

local function one(where, index, value, words, name, default)
    if value == nil then return default end
    api.Arg(where, index, value, 'string', name)
    for _, word in ipairs(words) do
        if word == value then return value end
    end
    api.Unknown('A marker ' .. name, value, words)
end

local function size(where, index, value, name, default)
    if value == nil then return default end
    return api.Number(where, index, value, MIN_SIZE, MAX_SIZE, name)
end

local function rotation(where, index, value)
    if value == nil then return { 0.0, 0.0, 0.0 } end
    local v = api.AsVector(3, where, index, value, 'rotation')
    return { v.x, v.y, v.z }
end

local function refused(where, why)
    if why == 'limit' then
        api.Fail('%s: the server or this resource is at its limit (1,024 on the server, 256 a resource)', where)
    end
    api.Fail('%s: %s', where, why)
end

local OPTIONS = {
    shape = true, radius = true, height = true, rotation = true, colour = true, alpha = true,
    trigger = true, visibleTo = true, bucket = true,
}

Marker:Function('Create', function(position, options)
    local where = 'Marker.Create'
    local x, y, z = api.Position(where, 1, position)
    options = api.Arg(where, 2, options, 'table?', 'options') or {}
    for key in pairs(options) do
        if not OPTIONS[key] then
            api.Unknown('A marker option', key, {
                'shape', 'radius', 'height', 'rotation', 'colour', 'alpha', 'trigger', 'visibleTo', 'bucket' })
        end
    end
    local spec = {
        position = { x, y, z },
        shape = one(where, 2, options.shape, SHAPES, 'shape', 'cylinder'),
        radius = size(where, 2, options.radius, 'radius', 1.0),
        height = size(where, 2, options.height, 'height', 1.0),
        rotation = rotation(where, 2, options.rotation),
        colour = one(where, 2, options.colour, COLOURS, 'colour', 'yellow'),
        alpha = options.alpha == nil and 1.0 or api.Number(where, 2, options.alpha, 0.0, 1.0, 'alpha'),
        trigger = api.Arg(where, 2, options.trigger, 'boolean?', 'trigger') ~= false,
        visibleTo = api.MarkPlayers(where, 2, options.visibleTo),
        bucket = api.MarkBucket(where, 2, options.bucket),
    }
    local id, why = marks(where).markerCreate(spec)
    if not id then refused(where, why) end
    local marker = Marker:New({ id = id })
    mine[id] = marker
    return marker
end)

-- The server's state of it, or nil when it is gone.
local function stateOf(self)
    local id = api.Data(self).id
    if mine[id] ~= self then return nil end
    local state = marks('Marker').markerState(id)
    if state == nil then mine[id] = nil end
    return state
end

local function change(self, where, key, value)
    if stateOf(self) == nil then return false end
    local ok, why = marks(where).markerSet(api.Data(self).id, key, value)
    if not ok and why ~= 'gone' then refused(where, why) end
    return ok
end

Marker:Function('Get', function(id)
    local found = mine[api.Arg('Marker.Get', 1, id, 'integer', 'id')]
    if found and stateOf(found) then return found end
    return nil
end)

Marker:Function('All', function()
    local ids = {}
    for id, marker in pairs(mine) do
        if stateOf(marker) then ids[#ids + 1] = id end
    end
    sort(ids)
    local list = {}
    for i, id in ipairs(ids) do list[i] = mine[id] end
    return list
end)

Marker:Property('Id', function(self) return api.Data(self).id end)

Marker:Method('Exists', function(self) return stateOf(self) ~= nil end)

Marker:Method('GetPosition', function(self)
    local state = stateOf(self)
    if state == nil then return nil end
    local at = state.position
    return api.Vector(3, at[1], at[2], at[3])
end)
Marker:Method('SetPosition', function(self, position)
    local where = 'marker:SetPosition'
    local x, y, z = api.Position(where, 1, position)
    return change(self, where, 'position', { x, y, z })
end)

Marker:Method('GetShape', function(self)
    local state = stateOf(self)
    return state and state.shape
end)

Marker:Method('GetRadius', function(self)
    local state = stateOf(self)
    return state and state.radius
end)
Marker:Method('SetRadius', function(self, metres)
    local where = 'marker:SetRadius'
    return change(self, where, 'radius', size(where, 1, metres, 'radius'))
end)

Marker:Method('GetHeight', function(self)
    local state = stateOf(self)
    return state and state.height
end)
Marker:Method('SetHeight', function(self, metres)
    local where = 'marker:SetHeight'
    return change(self, where, 'height', size(where, 1, metres, 'height'))
end)

Marker:Method('GetRotation', function(self)
    local state = stateOf(self)
    if state == nil then return nil end
    local r = state.rotation
    return api.Vector(3, r[1], r[2], r[3])
end)
Marker:Method('SetRotation', function(self, value)
    local where = 'marker:SetRotation'
    return change(self, where, 'rotation', rotation(where, 1, value))
end)

Marker:Method('GetColour', function(self)
    local state = stateOf(self)
    return state and state.colour
end)
Marker:Method('SetColour', function(self, colour)
    local where = 'marker:SetColour'
    api.Arg(where, 1, colour, 'string', 'colour')
    return change(self, where, 'colour', one(where, 1, colour, COLOURS, 'colour'))
end)

Marker:Method('GetAlpha', function(self)
    local state = stateOf(self)
    return state and state.alpha
end)
Marker:Method('SetAlpha', function(self, alpha)
    local where = 'marker:SetAlpha'
    return change(self, where, 'alpha', api.Number(where, 1, alpha, 0.0, 1.0, 'alpha'))
end)

Marker:Method('GetVisibleTo', function(self)
    local state = stateOf(self)
    return state and api.MarkPlayerList(state.visibleTo)
end)
Marker:Method('SetVisibleTo', function(self, list)
    local where = 'marker:SetVisibleTo'
    return change(self, where, 'visibleTo', api.MarkPlayers(where, 1, list) or false)
end)

Marker:Method('GetBucket', function(self)
    local state = stateOf(self)
    return state and state.bucket
end)
Marker:Method('SetBucket', function(self, value)
    local where = 'marker:SetBucket'
    local number = api.MarkBucket(where, 1, value)
    if number == nil then return change(self, where, 'bucket', false) end
    return change(self, where, 'bucket', number)
end)

Marker:Method('GetPlayers', function(self)
    if stateOf(self) == nil then return {} end
    return api.MarkPlayerList(marks('marker:GetPlayers').markerPlayers(api.Data(self).id) or {})
end)

Marker:Method('Delete', function(self)
    if stateOf(self) == nil then return false end
    local id = api.Data(self).id
    mine[id], deleted[id] = nil, self
    return marks('marker:Delete').markerDelete(id)
end)

local function heard(id, player)
    local marker, who = mine[id] or deleted[id], api.Player(player)
    if marker == nil or who == nil then return end
    return marker, who
end

Marker:Hook('OnEntered', { from = heard })
Marker:Hook('OnLeft', { from = heard })

Marker:ToString(function(self) return 'Marker ' .. api.Data(self).id end)
