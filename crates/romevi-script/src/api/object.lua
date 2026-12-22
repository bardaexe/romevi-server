-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Object (3.5): a shared object, a prop every game shows in the same place. An Entity; a
-- Pickup is an Object too. Its helpers are in entity.lua.
local api = ...

local Object = api.Class('Object', { var = 'object', extends = 'Entity', noun = 'object' })
api.EntityClass(Object)
local E = api.Entities

Object:Function('Create', function(model, position)
    local where = 'Object.Create'
    model = api.Model(where, 1, model)
    local x, y, z, w = api.Position(where, 2, position)
    return api.CreateEntity(where, 'object', model, x, y, z, w)
end)

Object:Function('Get', function(id)
    local found = api.EntityOf(api.Arg('Object.Get', 1, id, 'integer', 'id'))
    return api.Is(found, 'Object') and found or nil
end)

Object:Function('All', function() return api.EntityList({ object = true, pickup = true }) end)

Object:Method('IsFrozen', function(self)
    local found = api.State(self)
    return found ~= nil and E('object:IsFrozen').objectFrozen(found.id)
end)

Object:Method('SetFrozen', function(self, on)
    api.Arg('object:SetFrozen', 1, on, 'boolean', 'on')
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer('object:SetFrozen', E('object:SetFrozen').setObjectFrozen(found.id, on))
end)

Object:Method('HasCollision', function(self)
    local found = api.State(self)
    return found ~= nil and E('object:HasCollision').objectCollision(found.id)
end)

Object:Method('SetCollision', function(self, on)
    api.Arg('object:SetCollision', 1, on, 'boolean', 'on')
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer('object:SetCollision', E('object:SetCollision').setObjectCollision(found.id, on))
end)
