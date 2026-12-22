-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Interaction (3.32): a prompt of the game's own at a place, on an entity or on a player, that
-- players press or hold. The server keeps it (`P.ui`, the server's `ui.rs`): it sends each game
-- the interactions near its player and decides whether a use counts before Interaction.OnUsed.
--
-- An interaction is its resource's: another resource's are not in Get or All, and its hook
-- hears only its own. Its private state is { id, target, wire, options }, `options` as the
-- server has them; one on a model has the model's key as its target.
local api, P = ...
local type, ipairs, pairs, sort, tostring = type, ipairs, pairs, table.sort, tostring

local Interaction = api.Class('Interaction', { var = 'interaction' })
local mine = {}   -- id -> Interaction, this resource's

local MAX_LABEL, MIN_HOLD, MAX_HOLD = 60, 200, 10000
local MIN_RADIUS, MAX_RADIUS = 0.5, 10.0

local function ui(where)
    local found = P.ui
    if not found then api.Fail('%s: interactions need the server', where) end
    return found
end

-- The target as the server takes it, and as GetTarget gives it back.
local function target(where, value, offset)
    if api.Is(value, 'Player') then
        return { player = { id = value.Id, offset = offset } }, value
    end
    if api.Is(value, 'Vehicle') or api.Is(value, 'Ped') or api.Is(value, 'Object') then
        return { entity = { id = api.Data(value).id, offset = offset } }, value
    end
    if api.Is(value, 'Vector3') or api.Is(value, 'Vector4') or (type(value) == 'table' and not api.ClassOf(value)) then
        local x, y, z = api.Position(where, 1, value, 'target')
        return { position = { x, y, z } }, api.Vector(3, x, y, z)
    end
    api.Fail('%s: argument 1 (target) must be a Vector3, a Vehicle, a Ped, an Object or a Player, not %s',
        where, api.ClassOf(value) or type(value))
end

local function label(where, index, value)
    api.Arg(where, index, value, 'string', 'label')
    if #value < 1 or #value > MAX_LABEL then
        api.Fail('%s: argument %d (label) must be 1 to %d bytes, not %d', where, index, MAX_LABEL, #value)
    end
    return value
end

local function hold(where, index, value)
    value = api.Arg(where, index, value, 'integer?', 'hold') or 0
    if value ~= 0 and (value < MIN_HOLD or value > MAX_HOLD) then
        api.Fail('%s: argument %d (hold) must be 0 or %d to %d milliseconds, not %d', where, index, MIN_HOLD,
            MAX_HOLD, value)
    end
    return value
end

local function radius(where, index, value)
    if value == nil then return 1.5 end
    return api.Number(where, index, value, MIN_RADIUS, MAX_RADIUS, 'radius')
end

-- A player, a list of players, or nil: the ids.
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

local function bucket(where, index, value)
    if value == nil then return nil end
    if api.Is(value, 'Bucket') then return value.Id end
    value = api.Arg(where, index, value, 'integer', 'bucket')
    if value < 0 then api.Fail('%s: argument %d (bucket) must be 0 or more, not %d', where, index, value) end
    return value
end

local OPTIONS = {
    label = true, hold = true, radius = true, enabled = true, visibleTo = true, bucket = true,
    offset = true, facing = true, onFoot = true,
}

local function send(state)
    local o = state.options
    local t = state.wire
    if t.entity then t.entity.offset = o.offset end
    if t.player then t.player.offset = o.offset end
    if t.model then t.model.offset = o.offset end
    return {
        target = t, label = o.label, hold = o.hold, radius = o.radius, enabled = o.enabled,
        visibleTo = o.visibleTo, bucket = o.bucket, facing = o.facing, onFoot = o.onFoot,
    }
end

-- A new interaction from its target (`target(where, value, offset)`'s results) and options.
local function create(where, value, options, targetOf)
    api.Arg(where, 2, options, 'table', 'options')
    for key in pairs(options) do
        if not OPTIONS[key] then api.Unknown('An interaction option', key, {
            'label', 'hold', 'radius', 'enabled', 'visibleTo', 'bucket', 'offset', 'facing', 'onFoot' })
        end
    end
    local offset = { 0.0, 0.0, 0.0 }
    if options.offset ~= nil then
        local v = api.AsVector(3, where, 2, options.offset, 'offset')
        offset = { v.x, v.y, v.z }
    end
    local wire, shown = targetOf(where, value, offset)
    local o = {
        label = label(where, 2, options.label),
        hold = hold(where, 2, options.hold),
        radius = radius(where, 2, options.radius),
        enabled = api.Arg(where, 2, options.enabled, 'boolean?', 'enabled') ~= false,
        visibleTo = players(where, 2, options.visibleTo),
        bucket = bucket(where, 2, options.bucket),
        offset = offset,
        facing = api.Arg(where, 2, options.facing, 'boolean?', 'facing') ~= false,
        onFoot = api.Arg(where, 2, options.onFoot, 'boolean?', 'onFoot') ~= false,
    }
    local state = { target = shown, wire = wire, options = o }
    local id, why = ui(where).interactionCreate(send(state))
    if not id then
        if why == 'limit' then
            api.Fail('%s: the server or this resource is at its interaction limit (interaction_limit, interaction_resource_limit)', where)
        end
        api.Fail('%s: %s', where, why)
    end
    state.id = id
    local interaction = Interaction:New(state)
    mine[id] = interaction
    return interaction
end

Interaction:Function('Create', function(value, options)
    return create('Interaction.Create', value, options, target)
end)

Interaction:Function('CreateOnModel', function(model, options)
    return create('Interaction.CreateOnModel', model, options, function(where, value, offset)
        local key = api.Model(where, 1, value)
        return { model = { model = key, offset = offset } }, key
    end)
end)

-- Whether the server still has it (it goes with its entity, its player or its resource).
local function present(self)
    local state = api.Data(self)
    if mine[state.id] ~= self then return false end
    if ui('Interaction').interactionExists(state.id) then return true end
    mine[state.id] = nil
    return false
end

Interaction:Function('Get', function(id)
    local found = mine[api.Arg('Interaction.Get', 1, id, 'integer', 'id')]
    if found and present(found) then return found end
    return nil
end)

Interaction:Function('All', function()
    local ids = {}
    for id, interaction in pairs(mine) do
        if present(interaction) then ids[#ids + 1] = id end
    end
    sort(ids)
    local list = {}
    for i, id in ipairs(ids) do list[i] = mine[id] end
    return list
end)

Interaction:Property('Id', function(self) return api.Data(self).id end)

-- Change one option; false when it is gone.
local function change(self, key, value)
    if not present(self) then return false end
    local state = api.Data(self)
    state.options[key] = value
    return ui('Interaction').interactionUpdate(state.id, send(state))
end

Interaction:Method('GetTarget', function(self) return api.Data(self).target end)

Interaction:Method('GetPosition', function(self)
    if not present(self) then return nil end
    local at = ui('interaction:GetPosition').interactionPosition(api.Data(self).id)
    if at == nil then return nil end
    return api.Vector(3, at[1], at[2], at[3])
end)

Interaction:Method('SetPosition', function(self, position)
    local where = 'interaction:SetPosition'
    local x, y, z = api.Position(where, 1, position)
    local state = api.Data(self)
    if not state.wire.position then
        api.Fail('%s: only an interaction at a place moves; this one is on %s', where, tostring(state.target))
    end
    if not present(self) then return false end
    state.wire = { position = { x, y, z } }
    state.target = api.Vector(3, x, y, z)
    return ui(where).interactionUpdate(state.id, send(state))
end)

Interaction:Method('GetLabel', function(self) return api.Data(self).options.label end)
Interaction:Method('SetLabel', function(self, text)
    return change(self, 'label', label('interaction:SetLabel', 1, text))
end)

Interaction:Method('SetLabelFor', function(self, player, text)
    local where = 'interaction:SetLabelFor'
    api.Arg(where, 1, player, 'Player', 'player')
    if text ~= nil then text = label(where, 2, text) end
    if not present(self) then return false end
    return ui(where).interactionLabelFor(api.Data(self).id, player.Id, text)
end)

Interaction:Method('GetHold', function(self) return api.Data(self).options.hold end)
Interaction:Method('SetHold', function(self, ms)
    return change(self, 'hold', hold('interaction:SetHold', 1, ms))
end)

Interaction:Method('GetRadius', function(self) return api.Data(self).options.radius end)
Interaction:Method('SetRadius', function(self, metres)
    return change(self, 'radius', api.Number('interaction:SetRadius', 1, metres, MIN_RADIUS, MAX_RADIUS, 'radius'))
end)

Interaction:Method('IsEnabled', function(self) return api.Data(self).options.enabled end)
Interaction:Method('SetEnabled', function(self, enabled)
    return change(self, 'enabled', api.Arg('interaction:SetEnabled', 1, enabled, 'boolean', 'enabled'))
end)

Interaction:Method('SetEnabledFor', function(self, player, enabled)
    local where = 'interaction:SetEnabledFor'
    api.Arg(where, 1, player, 'Player', 'player')
    enabled = api.Arg(where, 2, enabled, 'boolean?', 'enabled')
    if not present(self) then return false end
    return ui(where).interactionEnableFor(api.Data(self).id, player.Id, enabled)
end)

Interaction:Method('GetVisibleTo', function(self)
    local ids = api.Data(self).options.visibleTo
    if ids == nil then return nil end
    local list = {}
    for _, id in ipairs(ids) do
        local player = api.Player(id)
        if player then list[#list + 1] = player end
    end
    return list
end)
Interaction:Method('SetVisibleTo', function(self, list)
    return change(self, 'visibleTo', players('interaction:SetVisibleTo', 1, list))
end)

Interaction:Method('GetBucket', function(self) return api.Data(self).options.bucket end)
Interaction:Method('SetBucket', function(self, value)
    return change(self, 'bucket', bucket('interaction:SetBucket', 1, value))
end)

Interaction:Method('Delete', function(self)
    if not present(self) then return false end
    local id = api.Data(self).id
    mine[id] = nil
    return ui('interaction:Delete').interactionDelete(id)
end)

Interaction:Hook('OnUsed', { from = function(id, player, at)
    local interaction, who = mine[id], api.Player(player)
    if interaction == nil or who == nil then return end
    return interaction, who, api.Vector(3, at[1], at[2], at[3])
end })

Interaction:ToString(function(self) return 'Interaction ' .. api.Data(self).id end)
