-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Vehicle (3.3): a shared vehicle, an Entity. Every game within range shows it; the game of its
-- driver simulates it. Its helpers are in entity.lua.
local api = ...
local type = type

local Vehicle = api.Class('Vehicle', { var = 'vehicle', extends = 'Entity' })
api.EntityClass(Vehicle)
local E = api.Entities
local seatArg, occupant = api.Seat, api.Occupant

Vehicle:Function('Create', function(model, position, heading)
    local where = 'Vehicle.Create'
    model = api.Model(where, 1, model)
    local x, y, z, w = api.Position(where, 2, position)
    heading = api.Arg(where, 3, heading, 'number?', 'heading') or w
    return api.CreateEntity(where, 'vehicle', model, x, y, z, heading)
end)

Vehicle:Function('Get', function(id)
    local found = api.EntityOf(api.Arg('Vehicle.Get', 1, id, 'integer', 'id'))
    return api.Is(found, 'Vehicle') and found or nil
end)

Vehicle:Function('All', function() return api.EntityList({ vehicle = true }) end)

local function reader(name, primitive, default)
    Vehicle:Method(name, function(self)
        local found = api.State(self)
        if not found then return default end
        local value = E('vehicle:' .. name)[primitive](found.id)
        if value == nil then return default end
        return value
    end)
end

local function healthSetter(name, primitive, low, high)
    Vehicle:Method(name, function(self, health)
        local where = 'vehicle:' .. name
        health = api.Number(where, 1, health, low, high, 'health')
        local found = api.State(self)
        if not found then return false, 'gone' end
        return api.Answer(where, E(where)[primitive](found.id, health))
    end)
end

reader('GetEngineHealth', 'engineHealth', nil)
healthSetter('SetEngineHealth', 'setEngineHealth', -4000, 1000)
reader('GetBodyHealth', 'bodyHealth', nil)
healthSetter('SetBodyHealth', 'setBodyHealth', 0, 1000)
reader('IsEngineOn', 'engineOn', false)

Vehicle:Method('SetEngineOn', function(self, on)
    api.Arg('vehicle:SetEngineOn', 1, on, 'boolean', 'on')
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer('vehicle:SetEngineOn', E('vehicle:SetEngineOn').setEngineOn(found.id, on))
end)

reader('IsLocked', 'locked', false)

Vehicle:Method('SetLocked', function(self, locked)
    api.Arg('vehicle:SetLocked', 1, locked, 'boolean', 'locked')
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer('vehicle:SetLocked', E('vehicle:SetLocked').setLocked(found.id, locked))
end)

Vehicle:Method('Destroy', function(self)
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer('vehicle:Destroy', E('vehicle:Destroy').destroy(found.id))
end)

reader('IsDestroyed', 'destroyed', false)

Vehicle:Method('GetOccupant', function(self, seat)
    seat = seatArg('vehicle:GetOccupant', 1, seat)
    local found = api.State(self)
    if not found then return nil end
    return occupant(E('vehicle:GetOccupant').occupant(found.id, seat))
end)

local function vehicleOf(ref)
    local vehicle = api.EntityRef(ref)
    if api.Is(vehicle, 'Vehicle') then return vehicle end
end

Vehicle:Hook('OnProposed', { asks = true, from = function(player, proposal)
    player = api.Player(player)
    if player == nil or type(proposal) ~= 'table' then return end
    local at = proposal.position or {}
    return player, {
        model = proposal.model,
        position = api.Vector(3, at[1] or 0, at[2] or 0, at[3] or 0),
        heading = proposal.heading,
    }
end })

Vehicle:Hook('OnEntering', { asks = true, from = function(ref, player, seat)
    local vehicle, who = vehicleOf(ref), api.Player(player)
    if vehicle == nil or who == nil then return end
    return vehicle, who, seat
end })

Vehicle:Hook('OnEntered', { from = function(ref, player, seat, fromSeat)
    local vehicle, who = vehicleOf(ref), api.Player(player)
    if vehicle == nil or who == nil then return end
    return vehicle, who, seat, fromSeat
end })

Vehicle:Hook('OnLeft', { from = function(ref, player, seat)
    local vehicle, who = vehicleOf(ref), api.Player(player)
    if vehicle == nil or who == nil then return end
    return vehicle, who, seat
end })

Vehicle:Hook('OnPedLeft', { from = function(ref, pedRef, seat)
    local vehicle, ped = vehicleOf(ref), api.EntityRef(pedRef)
    if vehicle == nil or not api.Is(ped, 'Ped') then return end
    return vehicle, ped, seat
end })

Vehicle:Hook('OnDestroyed', { from = function(ref)
    local vehicle = vehicleOf(ref)
    if vehicle == nil then return end
    return vehicle
end })
