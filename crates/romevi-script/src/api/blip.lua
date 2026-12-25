-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Blip: a mark on the players' map and radar, at a place, over an area, or following a player
-- or an entity. The server keeps it (`P.marks`, the server's `marks.rs`): it gives each game the
-- blips its player should see, and the game makes the game's own.
--
-- A blip is its resource's: another resource's are not in Get or All. It goes with the player
-- or entity it follows, and when its resource stops. Its private state is { id, target }.
local api, P = ...
local type, ipairs, pairs, sort = type, ipairs, pairs, table.sort

local Blip = api.Class('Blip', { var = 'blip' })
local mine = {}   -- id -> Blip, this resource's

local MIN_SCALE, MAX_SCALE = 0.1, 10.0
local MIN_AREA, MAX_AREA = 1.0, 10000.0
-- The most bytes of a label (the wire's `MAX_LABEL`).
local MAX_LABEL = 64
-- The game's own colours a blip takes, as a marker's.
local COLOURS = { 'red', 'green', 'blue', 'yellow', 'white' }

local function marks(where)
    local found = P.marks
    if not found then api.Fail('%s: blips need the server', where) end
    return found
end

-- What it is on: the target as the server takes it, and as GetTarget gives it back.
local function target(where, index, value)
    if api.Is(value, 'Player') then return { player = value.Id }, value end
    if api.Is(value, 'Vehicle') or api.Is(value, 'Ped') or api.Is(value, 'Object') then
        return { entity = api.Data(value).id }, value
    end
    if api.Is(value, 'Vector3') or api.Is(value, 'Vector4') or (type(value) == 'table' and not api.ClassOf(value)) then
        local x, y, z = api.Position(where, index, value, 'target')
        return { position = { x, y, z } }, api.Vector(3, x, y, z)
    end
    api.Fail('%s: argument %d (target) must be a Vector3, a Vehicle, a Ped, an Object or a Player, not %s',
        where, index, api.ClassOf(value) or type(value))
end

-- An icon: the name of one of the game's blip textures, its hash, or nil for the plain blip.
local function sprite(where, index, value)
    if value == nil then return nil end
    if type(value) == 'string' then
        if value == '' then api.Fail('%s: argument %d (sprite) must not be empty', where, index) end
        return P.hashOf(value)
    end
    return api.Arg(where, index, value, 'integer', 'sprite') & 0xFFFFFFFF
end

-- Its name on the map: 1 to MAX_LABEL bytes without control characters, or nil for none.
local function label(where, index, value)
    if value == nil then return nil end
    api.Arg(where, index, value, 'string', 'label')
    if value == '' or #value > MAX_LABEL then
        api.Fail('%s: argument %d (label) must be 1 to %d bytes, not %d', where, index, MAX_LABEL, #value)
    end
    if value:find('%c') then
        api.Fail('%s: argument %d (label) must not have control characters', where, index)
    end
    return value
end

-- One of the game's colours by its word, or nil for the blip's own.
local function colour(where, index, value)
    if value == nil then return nil end
    api.Arg(where, index, value, 'string', 'colour')
    for _, word in ipairs(COLOURS) do
        if word == value then return value end
    end
    api.Unknown('A blip colour', value, COLOURS)
end

-- A player, a list of players, or nil (everyone): the ids.
local function players(where, index, value)
    if value == nil then return nil end
    if api.Is(value, 'Player') then return { value.Id } end
    if type(value) ~= 'table' or api.ClassOf(value) then
        api.Fail('%s: argument %d (players) must be a Player or a list of players, not %s', where, index,
            api.ClassOf(value) or type(value))
    end
    local ids = {}
    for i, player in ipairs(value) do
        ids[i] = api.Arg(where, index, player, 'Player', 'players').Id
    end
    return ids
end
api.MarkPlayers = players

local function bucket(where, index, value)
    if value == nil then return nil end
    if api.Is(value, 'Bucket') then return value.Id end
    value = api.Arg(where, index, value, 'integer', 'bucket')
    if value < 0 then api.Fail('%s: argument %d (bucket) must be 0 or more, not %d', where, index, value) end
    return value
end
api.MarkBucket = bucket

-- The players of a list of ids that are still on the server.
local function playerList(ids)
    if ids == nil then return nil end
    local list = {}
    for _, id in ipairs(ids) do
        local player = api.Player(id)
        if player then list[#list + 1] = player end
    end
    return list
end
api.MarkPlayerList = playerList

-- Fails with the server's word for why not.
local function refused(where, why)
    if why == 'limit' then
        api.Fail('%s: the server or this resource is at its limit (1,024 on the server, 256 a resource)', where)
    end
    if why == 'gone' then api.Fail('%s: what it follows is gone', where) end
    api.Fail('%s: %s', where, why)
end

local OPTIONS = {
    sprite = true, scale = true, radius = true, flashing = true, everyZoom = true, label = true, colour = true,
    visibleTo = true, bucket = true,
}

Blip:Function('Create', function(value, options)
    local where = 'Blip.Create'
    options = api.Arg(where, 2, options, 'table?', 'options') or {}
    for key in pairs(options) do
        if not OPTIONS[key] then
            api.Unknown('A blip option', key,
                { 'sprite', 'scale', 'radius', 'flashing', 'everyZoom', 'label', 'colour', 'visibleTo', 'bucket' })
        end
    end
    local wire, shown = target(where, 1, value)
    local spec = {
        target = wire,
        sprite = sprite(where, 2, options.sprite),
        scale = options.scale == nil and 1.0 or api.Number(where, 2, options.scale, MIN_SCALE, MAX_SCALE, 'scale'),
        radius = options.radius ~= nil and api.Number(where, 2, options.radius, MIN_AREA, MAX_AREA, 'radius') or nil,
        flashing = api.Arg(where, 2, options.flashing, 'boolean?', 'flashing') == true,
        everyZoom = api.Arg(where, 2, options.everyZoom, 'boolean?', 'everyZoom') == true,
        label = label(where, 2, options.label),
        colour = colour(where, 2, options.colour),
        visibleTo = players(where, 2, options.visibleTo),
        bucket = bucket(where, 2, options.bucket),
    }
    local id, why = marks(where).blipCreate(spec)
    if not id then refused(where, why) end
    local blip = Blip:New({ id = id, target = shown })
    mine[id] = blip
    return blip
end)

-- Whether the server still has it (it goes with what it follows, or its resource).
local function present(self)
    local state = api.Data(self)
    if mine[state.id] ~= self then return false end
    if marks('Blip').blipState(state.id) then return true end
    mine[state.id] = nil
    return false
end

-- The server's state of it, or nil when it is gone.
local function stateOf(self)
    if mine[api.Data(self).id] ~= self then return nil end
    return marks('Blip').blipState(api.Data(self).id)
end

-- Change one thing; false when it is gone.
local function change(self, where, key, value)
    if not present(self) then return false end
    local ok, why = marks(where).blipSet(api.Data(self).id, key, value)
    if not ok and why ~= 'gone' then refused(where, why) end
    return ok
end

Blip:Function('Get', function(id)
    local found = mine[api.Arg('Blip.Get', 1, id, 'integer', 'id')]
    if found and present(found) then return found end
    return nil
end)

Blip:Function('All', function()
    local ids = {}
    for id, blip in pairs(mine) do
        if present(blip) then ids[#ids + 1] = id end
    end
    sort(ids)
    local list = {}
    for i, id in ipairs(ids) do list[i] = mine[id] end
    return list
end)

Blip:Property('Id', function(self) return api.Data(self).id end)

Blip:Method('Exists', function(self) return present(self) end)

Blip:Method('GetTarget', function(self) return api.Data(self).target end)

Blip:Method('SetTarget', function(self, value)
    local where = 'blip:SetTarget'
    local wire, shown = target(where, 1, value)
    local key, set = 'target', wire
    if wire.position then key, set = 'position', wire.position end
    local ok = change(self, where, key, set)
    if ok then api.Data(self).target = shown end
    return ok
end)

Blip:Method('GetPosition', function(self)
    if not present(self) then return nil end
    local at = marks('blip:GetPosition').blipPosition(api.Data(self).id)
    if at == nil then return nil end
    return api.Vector(3, at[1], at[2], at[3])
end)

Blip:Method('SetPosition', function(self, position)
    local where = 'blip:SetPosition'
    local x, y, z = api.Position(where, 1, position)
    local ok = change(self, where, 'position', { x, y, z })
    if ok then api.Data(self).target = api.Vector(3, x, y, z) end
    return ok
end)

Blip:Method('GetSprite', function(self)
    local state = stateOf(self)
    return state and state.sprite
end)
Blip:Method('SetSprite', function(self, value)
    local where = 'blip:SetSprite'
    return change(self, where, 'sprite', sprite(where, 1, value) or false)
end)

Blip:Method('GetScale', function(self)
    local state = stateOf(self)
    return state and state.scale
end)
Blip:Method('SetScale', function(self, scale)
    local where = 'blip:SetScale'
    return change(self, where, 'scale', api.Number(where, 1, scale, MIN_SCALE, MAX_SCALE, 'scale'))
end)

Blip:Method('GetRadius', function(self)
    local state = stateOf(self)
    return state and state.radius
end)
Blip:Method('SetRadius', function(self, metres)
    local where = 'blip:SetRadius'
    metres = api.Number(where, 1, metres, MIN_AREA, MAX_AREA, 'radius')
    if not present(self) then return false end
    local ok, why = marks(where).blipSet(api.Data(self).id, 'radius', metres)
    if not ok and why == 'state' then
        api.Fail('%s: only a blip made with a radius is an area', where)
    end
    return ok
end)

Blip:Method('IsFlashing', function(self)
    local state = stateOf(self)
    return state ~= nil and state.flashing
end)
Blip:Method('SetFlashing', function(self, flashing)
    local where = 'blip:SetFlashing'
    return change(self, where, 'flashing', api.Arg(where, 1, flashing, 'boolean', 'flashing'))
end)

Blip:Method('IsSeenAtEveryZoom', function(self)
    local state = stateOf(self)
    return state ~= nil and state.everyZoom
end)
Blip:Method('SetSeenAtEveryZoom', function(self, everyZoom)
    local where = 'blip:SetSeenAtEveryZoom'
    return change(self, where, 'everyZoom', api.Arg(where, 1, everyZoom, 'boolean', 'everyZoom'))
end)

Blip:Method('GetLabel', function(self)
    local state = stateOf(self)
    return state and state.label
end)
Blip:Method('SetLabel', function(self, value)
    local where = 'blip:SetLabel'
    return change(self, where, 'label', label(where, 1, value) or false)
end)

Blip:Method('GetColour', function(self)
    local state = stateOf(self)
    return state and state.colour
end)
Blip:Method('SetColour', function(self, value)
    local where = 'blip:SetColour'
    return change(self, where, 'colour', colour(where, 1, value) or false)
end)

Blip:Method('GetVisibleTo', function(self)
    local state = stateOf(self)
    return state and playerList(state.visibleTo)
end)
Blip:Method('SetVisibleTo', function(self, list)
    local where = 'blip:SetVisibleTo'
    return change(self, where, 'visibleTo', players(where, 1, list) or false)
end)

Blip:Method('GetBucket', function(self)
    local state = stateOf(self)
    return state and state.bucket
end)
Blip:Method('SetBucket', function(self, value)
    local where = 'blip:SetBucket'
    local number = bucket(where, 1, value)
    if number == nil then return change(self, where, 'bucket', false) end
    return change(self, where, 'bucket', number)
end)

Blip:Method('Delete', function(self)
    if not present(self) then return false end
    local id = api.Data(self).id
    mine[id] = nil
    return marks('blip:Delete').blipDelete(id)
end)

Blip:ToString(function(self) return 'Blip ' .. api.Data(self).id end)
