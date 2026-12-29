-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Entity (3.2): what vehicles, peds, objects and pickups have in common. Each of them is an
-- Entity; players are not. The server keeps them (`P.entities`, which only a server resource
-- has: the runtime's own tests start without one, so it is looked up at call time).
--
-- For the other entity files (vehicle, ped, object, pickup, door, relationshipgroup):
--   api.Entities(where)              the primitives, or an error that entities need the server
--   api.EntityOf(id)                 the object for an entity id, of its own class; nil for none
--   api.EntityRef(ref)               the object for a hook's reference { id, kind, model }
--   api.EntityArg(where, i, v, cls)  an argument that is an entity of class `cls` or its id: the
--                                    object, or nil when that id names nothing (the caller
--                                    answers `false, 'gone'`)
--   api.State(entity)                its state while it is in the world, else nil
--   api.Answer(where, ok, word)      a primitive's answer as a method returns it
--   api.TargetId(where, i, v)        a Player, a Ped or a Vehicle, or its id: the id
--
-- For the Player and World hooks (player.lua, world.lua), api.Entity(id) is api.EntityOf(id), and
-- nil where there are no entities (a runtime without the server). A player is api.Player(id)
-- (player.lua): the connected Player of an id, or nil.
--   api.Position(where, i, v)        x, y, z and the heading of a Vector4 (or nil)
--   api.Model(where, i, v), api.Weapon(where, i, v), api.Number(where, i, v, low, high, name)
local api, P = ...
local type, mathtype, sqrt, tostring, ipairs, pairs = type, math.type, math.sqrt, tostring, ipairs,
    pairs

local Entity = api.Class('Entity', { var = 'entity', noun = 'entity' })
local BASE = 1048576
local BUILDERS = {
    vehicle = api.Extend('Vehicle'), ped = api.Extend('Ped'), object = api.Extend('Object'),
    pickup = api.Extend('Pickup'),
}
local NAMES = { vehicle = 'Vehicle', ped = 'Ped', object = 'Object', pickup = 'Pickup' }

function api.Entities(where)
    local found = P.entities
    if not found then api.Fail('%s: entities need the server', where) end
    return found
end
local E = api.Entities

-- The one object for entity `id`, which is a `kind` of `model`. An id the server gives again to
-- something else is a new object.
local function make(id, kind, model)
    local builder = BUILDERS[kind]
    if not builder then return nil end
    local function create() return builder:New({ id = id, kind = kind, model = model }) end
    local object = Entity:Cached(id, create)
    local state = api.Data(object)
    if state.kind ~= kind or state.model ~= model then
        Entity:Forget(id)
        object = Entity:Cached(id, create)
    end
    return object
end

function api.EntityOf(id)
    if mathtype(id) ~= 'integer' or id < BASE then return nil end
    local kind, model = E('Entity').info(id)
    if not kind then return nil end
    return make(id, kind, model)
end

function api.Entity(id)
    if not P.entities then return nil end
    return api.EntityOf(id)
end

function api.EntityRef(ref)
    if type(ref) ~= 'table' or mathtype(ref.id) ~= 'integer' then return nil end
    if ref.kind then return make(ref.id, ref.kind, ref.model) end
    local cache = Entity.cache
    return cache and cache[ref.id] or nil
end

-- Its state while the server still has it as the same thing; nil when it is gone.
function api.State(entity)
    local state = api.Data(entity)
    local kind, model = E('Entity').info(state.id)
    if kind ~= state.kind or model ~= state.model then return nil end
    return state
end
local alive = api.State

function api.EntityArg(where, index, value, expected, name)
    if mathtype(value) == 'integer' or mathtype(value) == 'float' then
        local id = api.Arg(where, index, value, 'integer', name)
        local found = api.EntityOf(id)
        if found == nil then return nil end
        value = found
    end
    return api.Arg(where, index, value, expected, name)
end

local REASONS = {
    gone = true, dead = true, ['not-spawned'] = true, taken = true, locked = true,
    ['too-far'] = true, bucket = true, ['not-yours'] = true, refused = true, destroyed = true,
    ['engine-locked'] = true, alive = true, ['in-vehicle'] = true,
    down = true, unsupported = true, full = true, ['many-out'] = true, occupied = true, out = true, street = true,
}
local MISTAKES = {
    state = 'not a valid value: a number that is not finite, a place off the map or a name that is not one',
    limit = 'the server or this resource is at its entity limit',
    seat = 'no such seat',
    busy = 'the server is busy; try again',
}

function api.Answer(where, ok, why)
    if ok then return true end
    if why == nil then return false end
    if REASONS[why] then return false, why end
    api.Fail('%s: %s', where, MISTAKES[why] or why)
end
local answer = api.Answer

-- Targets ------------------------------------------------------------------------------------

-- A target (3: a Player, a Ped or a Vehicle, or its id): the id.
function api.TargetId(where, index, value, name)
    if type(value) == 'table' then
        if api.Is(value, 'Player') then return value.Id end
        if api.Is(value, 'Ped') or api.Is(value, 'Vehicle') then return api.Data(value).id end
        api.Fail('%s: argument %d (%s) must be a Player, a Ped or a Vehicle, or its id', where, index,
            name or 'target')
    end
    return api.Arg(where, index, value, 'integer', name or 'target')
end

-- Arguments ----------------------------------------------------------------------------------

function api.Position(where, index, value, name)
    if api.Is(value, 'Vector4') then
        local x, y, z, w = value:Unpack()
        return x, y, z, w
    end
    local v = api.AsVector(3, where, index, value, name or 'position')
    return v.x, v.y, v.z, nil
end

function api.Model(where, index, value)
    if type(value) == 'string' and value ~= '' then return P.modelKey(value) end
    if mathtype(value) == 'integer' and value ~= 0 then return value end
    api.Fail("%s: argument %d (model) must be a model's name or its 64-bit key (Hash.Model(name)), not %s",
        where, index, type(value) == 'string' and "''" or tostring(value))
end

function api.Weapon(where, index, value)
    if type(value) == 'string' and value ~= '' then return P.hashOf(value) end
    if mathtype(value) == 'integer' and value ~= 0 then return value & 0xFFFFFFFF end
    api.Fail("%s: argument %d (weapon) must be a weapon's name or its hash, not %s", where, index,
        type(value) == 'string' and "''" or tostring(value))
end

-- A finite number from low to high.
function api.Number(where, index, value, low, high, name)
    value = api.Arg(where, index, value, 'number', name)
    if value ~= value or value < low or value > high then
        api.Fail('%s: argument %d (%s) must be from %s to %s, not %s', where, index, name, low, high,
            tostring(value))
    end
    return value
end

-- The bucket the Bucket class gives for a number, while there is one; else the number.
local function bucketOf(number)
    if number == nil then return nil end
    if api.Bucket then return api.Bucket(number) end
    return number
end

-- A bucket argument: a Bucket or its number. The Bucket class's own check while there is one.
local function bucketNumber(where, index, value)
    if api.AsBucket then
        local bucket = api.AsBucket(where, index, value)
        if type(bucket) == 'number' then return bucket end
        return bucket.Id
    end
    if type(value) == 'table' and api.ClassOf(value) == 'Bucket' then return value.Id end
    value = api.Arg(where, index, value, 'integer', 'bucket')
    if value < 0 or value > 4294967295 then
        api.Fail('%s: argument %d (bucket) must be from 0 to 4294967295, not %d', where, index, value)
    end
    return value
end

local DRIVER, MAX_SEAT = -1, 15

function api.Seat(where, index, seat, default)
    if seat == nil and default ~= nil then return default end
    seat = api.Arg(where, index, seat, 'integer', 'seat')
    if seat < DRIVER or seat > MAX_SEAT then
        api.Fail('%s: argument %d (seat) must be from -1 (the driver) to %d, not %d', where, index, MAX_SEAT, seat)
    end
    return seat
end

-- A ped or a player by the id a seat holds.
function api.Occupant(id)
    if id == nil then return nil end
    if id >= 1048576 then return api.EntityOf(id) end
    return api.Player(id)
end

-- Making a new one: the class's own error when the server says no.
function api.CreateEntity(where, kind, model, x, y, z, heading, respawnMs)
    local id, why = E(where).create(kind, model, x, y, z, heading or 0.0, respawnMs)
    if not id then
        if why == 'state' then
            api.Fail('%s: the place is off the map, or the model or a number is not one', where)
        elseif why == 'limit' then
            api.Fail('%s: the server or this resource is at its entity limit', where)
        end
        api.Fail('%s: %s', where, why)
    end
    return api.EntityOf(id)
end

-- Entity ---------------------------------------------------------------------------------------

function api.EntityString(entity)
    local state = api.Data(entity)
    return NAMES[state.kind] .. ' ' .. state.id
end

-- The objects of these kinds, by id.
function api.EntityList(kinds)
    local ids, found, models = E('Entity').list()
    local list = {}
    for i, id in ipairs(ids) do
        local kind = found[i]
        if kinds == nil or kinds[kind] then
            list[#list + 1] = make(id, kind, models[i])
        end
    end
    return list
end

Entity:Function('Get', function(id)
    return api.EntityOf(api.Arg('Entity.Get', 1, id, 'integer', 'id'))
end)
Entity:Function('All', function() return api.EntityList(nil) end)

Entity:Property('Id', function(self) return api.Data(self).id end)
Entity:Property('Kind', function(self) return api.Data(self).kind end)
Entity:Property('Model', function(self) return api.Data(self).model end)

Entity:Method('Exists', function(self) return alive(self) ~= nil end)

Entity:Method('Delete', function(self)
    local state = alive(self)
    return state ~= nil and E('entity:Delete').delete(state.id)
end)

Entity:Method('GetPosition', function(self)
    local state = alive(self)
    if not state then return nil end
    local x, y, z = E('entity:GetPosition').position(state.id)
    if x == nil then return nil end
    return api.Vector(3, x, y, z)
end)

Entity:Method('SetPosition', function(self, position)
    local x, y, z = api.Position('entity:SetPosition', 1, position)
    local state = alive(self)
    if not state then return false, 'gone' end
    return answer('entity:SetPosition', E('entity:SetPosition').setPosition(state.id, x, y, z))
end)

Entity:Method('GetHeading', function(self)
    local state = alive(self)
    return state and E('entity:GetHeading').heading(state.id) or nil
end)

Entity:Method('SetHeading', function(self, heading)
    heading = api.Number('entity:SetHeading', 1, heading, -1e9, 1e9, 'heading')
    local state = alive(self)
    if not state then return false, 'gone' end
    return answer('entity:SetHeading', E('entity:SetHeading').setHeading(state.id, heading))
end)

Entity:Method('GetRotation', function(self)
    local state = alive(self)
    if not state then return nil end
    local pitch, roll, heading = E('entity:GetRotation').rotation(state.id)
    if pitch == nil then return nil end
    return api.Vector(3, pitch, roll, heading)
end)

-- Degrees brought into -180 to 180, as the game keeps an angle.
local HALF_TURN, FULL_TURN = 180, 360
local function wrapped(degrees) return (degrees + HALF_TURN) % FULL_TURN - HALF_TURN end

Entity:Method('SetRotation', function(self, rotation)
    local where = 'entity:SetRotation'
    local v = api.AsVector(3, where, 1, rotation, 'rotation')
    for _, part in ipairs({ v.x, v.y, v.z }) do
        if part ~= part or part == math.huge or part == -math.huge then
            api.Fail('%s: argument 1 (rotation) must be finite numbers of degrees, not %s', where,
                tostring(part))
        end
    end
    local state = alive(self)
    if not state then return false, 'gone' end
    return answer(where, E(where).setRotation(state.id, wrapped(v.x), wrapped(v.y), wrapped(v.z)))
end)

Entity:Method('GetVelocity', function(self)
    local state = alive(self)
    if not state then return nil end
    local x, y, z = E('entity:GetVelocity').velocity(state.id)
    if x == nil then return nil end
    return api.Vector(3, x, y, z)
end)

Entity:Method('SetVelocity', function(self, velocity)
    local v = api.AsVector(3, 'entity:SetVelocity', 1, velocity, 'velocity')
    local state = alive(self)
    if not state then return false, 'gone' end
    return answer('entity:SetVelocity', E('entity:SetVelocity').setVelocity(state.id, v.x, v.y, v.z))
end)

Entity:Method('GetSpeed', function(self)
    local state = alive(self)
    if not state then return nil end
    local x, y, z = E('entity:GetSpeed').velocity(state.id)
    if x == nil then return nil end
    return sqrt(x * x + y * y + z * z)
end)

Entity:Method('GetBucket', function(self)
    local state = alive(self)
    return state and bucketOf(E('entity:GetBucket').bucket(state.id)) or nil
end)

Entity:Method('SetBucket', function(self, bucket)
    bucket = bucketNumber('entity:SetBucket', 1, bucket)
    local state = alive(self)
    if not state then return false, 'gone' end
    return answer('entity:SetBucket', E('entity:SetBucket').setBucket(state.id, bucket))
end)

Entity:Method('GetCreator', function(self)
    local state = alive(self)
    if not state then return nil end
    local kind, who = E('entity:GetCreator').creator(state.id)
    if kind == 'player' then return api.Player(who) end
    return who
end)

Entity:Method('GetSimulator', function(self)
    local state = alive(self)
    return state and api.Player(E('entity:GetSimulator').simulator(state.id)) or nil
end)

Entity:Method('IsFromStreets', function(self)
    local state = alive(self)
    return state ~= nil and E('entity:IsFromStreets').street(state.id)
end)

local LIFETIMES = { resource = 0, creator = 1, forever = 2 }

Entity:Method('SetLifetime', function(self, mode)
    api.Arg('entity:SetLifetime', 1, mode, 'string', 'mode')
    local code = LIFETIMES[mode]
    if code == nil then
        api.Fail("entity:SetLifetime: argument 1 (mode) must be 'resource', 'creator' or 'forever', not '%s'", mode)
    end
    local state = alive(self)
    if not state then return false, 'gone' end
    return answer('entity:SetLifetime', E('entity:SetLifetime').setLifetime(state.id, code))
end)

-- Data -----------------------------------------------------------------------------------------
-- The server's own, shared by every resource, as the players' (player.lua) without saving:
-- E.setData(id, key, json) (json nil clears the key) and E.clearData(id) true, or false and a
-- reason (`gone`, `limit`); E.data(id, key) the JSON; E.allData(id) keys to JSON, nil for an
-- entity without data. Both read inside Entity.OnRemoved, and find nothing after it.

local function shelf(where)
    local found = E(where)
    if not (found.setData and found.data and found.allData and found.clearData) then
        api.Fail('%s: shared entity data needs the server', where)
    end
    return found
end

Entity:Method('SetData', function(self, key, value)
    local where = 'entity:SetData'
    key = api.DataKey(where, key)
    local text = api.DataValue(where, value)
    local data = shelf(where)
    local state = alive(self)
    if not state then return false, 'gone' end
    return data.setData(state.id, key, text)
end)

Entity:Method('GetData', function(self, key)
    key = api.DataKey('entity:GetData', key)
    return api.DataDecoded((shelf('entity:GetData').data(api.Data(self).id, key)))
end)

Entity:Method('GetAllData', function(self)
    local all = {}
    for key, text in pairs(shelf('entity:GetAllData').allData(api.Data(self).id) or {}) do
        all[key] = api.DataDecoded(text)
    end
    return all
end)

Entity:Method('ClearData', function(self, key)
    local where = 'entity:ClearData'
    if key ~= nil then key = api.DataKey(where, key) end
    local data = shelf(where)
    local state = alive(self)
    if not state then return false, 'gone' end
    if key == nil then return data.clearData(state.id) end
    return data.setData(state.id, key, nil)
end)

Entity:Hook('OnCreated', { from = function(ref, creator)
    local entity = api.EntityRef(ref)
    if entity == nil then return end
    if mathtype(creator) == 'integer' then creator = api.Player(creator) end
    return entity, creator
end })

Entity:Hook('OnRemoved', { from = function(ref, reason)
    local entity = api.EntityRef(ref)
    if entity == nil then return end
    return entity, reason
end })

Entity:Hook('OnSimulatorChanged', { from = function(ref, simulator, previous)
    local entity = api.EntityRef(ref)
    if entity == nil then return end
    return entity, api.Player(simulator), api.Player(previous)
end })

Entity:Hook('OnDetached', { from = function(ref, target, reason)
    local entity = api.EntityRef(ref)
    if entity == nil then return end
    if type(target) == 'table' then return entity, api.EntityRef(target), reason end
    return entity, target ~= nil and api.Player(target) or nil, reason
end })

-- One key of an entity's shared data: `change = { key, value, old, resource }`.
Entity:Hook('OnDataChanged', { from = function(ref, change)
    local entity = api.EntityRef(ref)
    if entity == nil or type(change) ~= 'table' then return end
    return entity, { key = change.key, value = change.value, old = change.old, resource = change.resource }
end })

-- What every entity class shares: its text in a log, and crossing to another resource by id.
function api.EntityClass(C)
    C:ToString(api.EntityString)
    C:Transfer(function(entity)
        local state = api.Data(entity)
        return { state.id, state.kind, state.model }
    end, function(values)
        return make(values[1], values[2], values[3])
    end)
end
api.EntityClass(Entity)
