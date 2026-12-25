-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- ParticleEffect: the game's particle effects, played once at a place or looped at a place or on
-- an entity. The server keeps the loops (`P.particles`, the server's `particles.rs`): it gives
-- each game the effects near its player, a game that comes near later included, and the game
-- plays them once their asset has loaded.
--
-- A loop is its resource's: another resource's are not in Get or All. It goes with the entity it
-- runs on, and fades out when its resource stops. Its private state is { id }.
local api, P = ...
local type, pairs, ipairs, sort = type, pairs, ipairs, table.sort

local ParticleEffect = api.Class('ParticleEffect', { var = 'effect' })
local mine = {}   -- id -> ParticleEffect, this resource's

-- The longest name of an asset or an effect, in bytes.
local MAX_NAME = 64
-- The largest scale (the wire's `MAX_SCALE`); the game's own size is 1.
local MIN_SCALE, MAX_SCALE = 0.01, 10.0
-- A tint's parts: 0 to 255, as the game's colours count.
local MAX_PART = 255
-- The farthest an offset on an entity reaches, in metres (the server's `OFFSET`).
local MAX_OFFSET = 50.0

local function particles(where)
    local found = P.particles
    if not found then api.Fail('%s: particle effects need the server', where) end
    return found
end

-- An asset's or an effect's name, or its hash.
local function named(where, index, value, name)
    if type(value) == 'string' then
        if value == '' or #value > MAX_NAME then
            api.Fail('%s: argument %d (%s) must be 1 to %d bytes, not %d', where, index, name, MAX_NAME, #value)
        end
        return P.hashOf(value)
    end
    return api.Arg(where, index, value, 'integer', name) & 0xFFFFFFFF
end

-- A tint: { r, g, b } of 0 to 255, as the wire's parts of 0 to 1; nil for none.
local function tint(where, index, value)
    if value == nil then return nil end
    api.Arg(where, index, value, 'table', 'tint')
    local parts = {}
    for i, key in ipairs({ 'r', 'g', 'b' }) do
        parts[i] = api.Number(where, index, value[key], 0, MAX_PART, 'tint.' .. key) / MAX_PART
    end
    return parts
end

local function vector(where, index, value, name)
    if value == nil then return { 0.0, 0.0, 0.0 } end
    local v = api.AsVector(3, where, index, value, name)
    return { v.x, v.y, v.z }
end

local OPTIONS = { rotation = true, offset = true, scale = true, alpha = true, tint = true, bucket = true }
local OPTION_NAMES = { 'rotation', 'offset', 'scale', 'alpha', 'tint', 'bucket' }

-- The spec the server takes, from the arguments every function shares.
local function spec(where, asset, name, options)
    options = api.Arg(where, 4, options, 'table?', 'options') or {}
    for key in pairs(options) do
        if not OPTIONS[key] then api.Unknown('A particle effect option', key, OPTION_NAMES) end
    end
    return {
        asset = named(where, 1, asset, 'asset'),
        name = named(where, 2, name, 'name'),
        rotation = vector(where, 4, options.rotation, 'rotation'),
        scale = options.scale == nil and 1.0 or api.Number(where, 4, options.scale, MIN_SCALE, MAX_SCALE, 'scale'),
        alpha = options.alpha == nil and 1.0 or api.Number(where, 4, options.alpha, 0, 1, 'alpha'),
        tint = tint(where, 4, options.tint),
        bucket = api.MarkBucket(where, 4, options.bucket),
    }, options
end

-- Fails with the server's word for why not.
local function refused(where, why)
    if why == 'limit' then
        api.Fail('%s: the server or this resource is at its limit (256 loops on the server, 64 a resource)', where)
    end
    if why == 'gone' then api.Fail('%s: the entity is gone', where) end
    api.Fail('%s: a value is out of range', where)
end

ParticleEffect:Function('Play', function(asset, name, position, options)
    local where = 'ParticleEffect.Play'
    local wire = spec(where, asset, name, options)
    local x, y, z = api.Position(where, 3, position)
    wire.position = { x, y, z }
    local games, why = particles(where).particlePlay(wire)
    if not games then refused(where, why) end
    return games
end)

ParticleEffect:Function('Create', function(asset, name, target, options)
    local where = 'ParticleEffect.Create'
    local wire, given = spec(where, asset, name, options)
    if api.Is(target, 'Vehicle') or api.Is(target, 'Ped') or api.Is(target, 'Object') then
        wire.entity = api.Data(target).id
        local offset = vector(where, 4, given.offset, 'offset')
        for _, part in ipairs(offset) do
            if part ~= part or part < -MAX_OFFSET or part > MAX_OFFSET then
                api.Fail('%s: argument 4 (offset) must be within %s metres of the entity', where, MAX_OFFSET)
            end
        end
        wire.position = offset
    else
        if given.offset ~= nil then api.Fail('%s: an offset is only for an effect on an entity', where) end
        local x, y, z = api.Position(where, 3, target, 'target')
        wire.position = { x, y, z }
    end
    local id, why = particles(where).particleStart(wire)
    if not id then refused(where, why) end
    local effect = ParticleEffect:New({ id = id })
    mine[id] = effect
    return effect
end)

-- The server's state of it, or nil when it is gone.
local function stateOf(self)
    local id = api.Data(self).id
    if mine[id] ~= self then return nil end
    local state = particles('ParticleEffect').particleState(id)
    if state == nil then mine[id] = nil end
    return state
end

-- Change how it is drawn; false when it is gone.
local function change(self, where, key, value)
    if stateOf(self) == nil then return false end
    local ok, why = particles(where).particleSet(api.Data(self).id, key, value)
    if not ok and why ~= 'gone' then refused(where, why) end
    return ok
end

ParticleEffect:Function('Get', function(id)
    local found = mine[api.Arg('ParticleEffect.Get', 1, id, 'integer', 'id')]
    if found and stateOf(found) then return found end
    return nil
end)

ParticleEffect:Function('All', function()
    local ids = {}
    for id, effect in pairs(mine) do
        if stateOf(effect) then ids[#ids + 1] = id end
    end
    sort(ids)
    local list = {}
    for i, id in ipairs(ids) do list[i] = mine[id] end
    return list
end)

ParticleEffect:Property('Id', function(self) return api.Data(self).id end)

ParticleEffect:Method('Exists', function(self) return stateOf(self) ~= nil end)

ParticleEffect:Method('GetScale', function(self)
    local state = stateOf(self)
    return state and state.scale
end)
ParticleEffect:Method('SetScale', function(self, scale)
    local where = 'effect:SetScale'
    return change(self, where, 'scale', api.Number(where, 1, scale, MIN_SCALE, MAX_SCALE, 'scale'))
end)

ParticleEffect:Method('GetAlpha', function(self)
    local state = stateOf(self)
    return state and state.alpha
end)
ParticleEffect:Method('SetAlpha', function(self, alpha)
    local where = 'effect:SetAlpha'
    return change(self, where, 'alpha', api.Number(where, 1, alpha, 0, 1, 'alpha'))
end)

ParticleEffect:Method('GetTint', function(self)
    local state = stateOf(self)
    if not state or not state.tint then return nil end
    local parts = state.tint
    local round = function(part) return math.floor(part * MAX_PART + 0.5) end
    return { r = round(parts[1]), g = round(parts[2]), b = round(parts[3]) }
end)
ParticleEffect:Method('SetTint', function(self, value)
    local where = 'effect:SetTint'
    return change(self, where, 'tint', tint(where, 1, value) or false)
end)

-- Ends it in every game: its particles fade out, or go at once.
local function stop(self, where, atOnce)
    if stateOf(self) == nil then return false end
    local id = api.Data(self).id
    mine[id] = nil
    return particles(where).particleStop(id, atOnce)
end

ParticleEffect:Method('Stop', function(self) return stop(self, 'effect:Stop', false) end)
ParticleEffect:Method('Remove', function(self) return stop(self, 'effect:Remove', true) end)

ParticleEffect:ToString(function(self) return 'ParticleEffect ' .. api.Data(self).id end)
