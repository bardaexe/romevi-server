-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Model: how large a model is and what bones it has, and with that an entity's size and the place
-- of its bones. The server has no game files: it asks a game once for each model and keeps the
-- answer (P.modelFacts, P.modelSize, P.modelBones, P.modelBone, the server's resources/models.rs).
-- A bone here is where the model rests; `entity:AskBone` asks the game that moves the entity where
-- a bone is now.
local api, P = ...
local type = type

local Model = api.Group('Model')

-- How long Model.Learn waits for a game's answer, and how often it looks, in milliseconds.
local LEARNS_WITHIN, LOOKS_EVERY = 30000, 50
-- The rotation order of the whole API (romevi_session::entity::Body::rotation).
local ROTATION_ORDER = 2

local function server(where)
    if not P.modelFacts then api.Fail('%s: models are asked on the server', where) end
end

-- Whether `key` is known now; a game is asked when it is not.
local function known(where, key)
    server(where)
    return P.modelFacts(key) == 'known'
end

local function sizeOf(where, key)
    if not known(where, key) then return nil end
    local a, b, c, d, e, f = P.modelSize(key)
    return api.Vector(3, a, b, c), api.Vector(3, d, e, f)
end

local function bonesOf(where, key)
    return known(where, key) and P.modelBones(key) or nil
end

local function boneName(where, index, value)
    value = api.Arg(where, index, value, 'string', 'bone')
    if value == '' then api.Fail('%s: argument %d (bone) must not be empty', where, index) end
    return value
end

-- A bone as scripts see it; nil when the model is not known or lacks it.
local function boneOf(where, key, name)
    if not known(where, key) then return nil end
    local index, found, parent, x, y, z, pitch, roll, yaw = P.modelBone(key, name)
    if index == nil then return nil end
    return {
        name = found,
        index = index,
        parent = parent,
        offset = api.Vector(3, x, y, z),
        rotation = api.Vector(3, pitch, roll, yaw),
    }
end

Model:Function('IsKnown', function(model)
    return known('Model.IsKnown', api.Model('Model.IsKnown', 1, model))
end)

Model:Function('Learn', function(model)
    local key = api.Model('Model.Learn', 1, model)
    server('Model.Learn')
    local promise = api.NewPromise()
    local Thread = api.Public('Thread')
    local waited = 0
    local function look()
        local facts = P.modelFacts(key)
        if facts ~= 'asked' or waited >= LEARNS_WITHIN then
            api.Resolve(promise, facts == 'known')
            return true
        end
        return false
    end
    if look() then return promise end
    Thread.Create(function()
        repeat
            Thread.Wait(LOOKS_EVERY)
            waited = waited + LOOKS_EVERY
        until look()
    end)
    return promise
end)

Model:Function('GetSize', function(model)
    return sizeOf('Model.GetSize', api.Model('Model.GetSize', 1, model))
end)

Model:Function('GetBones', function(model)
    return bonesOf('Model.GetBones', api.Model('Model.GetBones', 1, model))
end)

Model:Function('GetBone', function(model, bone)
    local where = 'Model.GetBone'
    return boneOf(where, api.Model(where, 1, model), boneName(where, 2, bone))
end)

local Entity = api.Extend('Entity')

Entity:Method('GetSize', function(self)
    local state = api.State(self)
    if not state then return nil end
    return sizeOf('entity:GetSize', state.model)
end)

Entity:Method('GetBones', function(self)
    local state = api.State(self)
    return state and bonesOf('entity:GetBones', state.model) or nil
end)

Entity:Method('GetBonePosition', function(self, bone, offset)
    local where = 'entity:GetBonePosition'
    boneName(where, 1, bone)
    local from = offset == nil and api.Vector(3, 0, 0, 0) or api.AsVector(3, where, 2, offset, 'offset')
    local state = api.State(self)
    local found = state and boneOf(where, state.model, bone)
    if not found then return nil end
    local at, turn = self:GetPosition(), self:GetRotation()
    if at == nil or turn == nil then return nil end
    -- The offset in the bone's frame, the bone's in the entity's, the entity's in the world.
    local rest, own = found.rotation, found.offset
    local x, y, z = P.turned(from.x, from.y, from.z, rest.x, rest.y, rest.z)
    x, y, z = P.turned(own.x + x, own.y + y, own.z + z, turn.x, turn.y, turn.z)
    return api.Vector(3, at.x + x, at.y + y, at.z + z),
        api.Vector(3, P.bothTurns(turn.x, turn.y, turn.z, rest.x, rest.y, rest.z))
end)

-- Ask `player`'s game a native about `subject` ({ entity = id } or { player = id }): `answered`
-- gets its first result, or nil and why not.
local function ask(player, domain, name, answered, subject, ...)
    local ok, why = P.nativeCall(player, (P.nativeFind(domain, name)), function(status, result)
        if status == 'ok' then return answered(result) end
        answered(nil, result)
    end, subject, ...)
    if not ok then answered(nil, why) end
end

local function vector(value)
    if type(value) ~= 'table' or type(value.x) ~= 'number' then return nil end
    return api.Vector(3, value.x, value.y, value.z)
end

-- Where `bone` of `subject` is in `player`'s game now.
local function live(player, subject, bone)
    local promise = api.NewPromise()
    local function failed(why) api.Reject(promise, why or 'the game did not say') end
    ask(player, 'Entity', 'GET_ENTITY_BONE_INDEX_BY_NAME', function(index, why)
        if index == nil then return failed(why) end
        if index < 0 then return failed('no such bone') end
        ask(player, 'Entity', 'GET_WORLD_POSITION_OF_ENTITY_BONE', function(at, whyNot)
            local position = vector(at)
            if not position then return failed(whyNot) end
            ask(player, 'Entity', '_GET_HEADING_OF_ENTITY_BONE', function(turn, noTurn)
                local radians = vector(turn)
                -- The game counts radians, scripts degrees.
                local rotation = radians and api.Vector(3, math.deg(radians.x), math.deg(radians.y),
                    math.deg(radians.z))
                if not rotation then return failed(noTurn) end
                api.Resolve(promise, { position = position, rotation = rotation })
            end, subject, index, false, ROTATION_ORDER)
        end, subject, index)
    end, subject, P.hashOf(bone))
    return promise
end

Entity:Method('AskBone', function(self, bone)
    local where = 'entity:AskBone'
    boneName(where, 1, bone)
    server(where)
    local simulator = self:GetSimulator()
    if simulator == nil then
        local promise = api.NewPromise()
        api.Reject(promise, 'no game simulates it now')
        return promise
    end
    return live(simulator.Id, { entity = self.Id }, bone)
end)

api.Extend('Player'):Method('AskBone', function(self, bone)
    local where = 'player:AskBone'
    boneName(where, 1, bone)
    server(where)
    return live(self.Id, { player = self.Id }, bone)
end)
