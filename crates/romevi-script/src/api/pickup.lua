-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Pickup (3.6): an object a player takes by walking into it. An Object. What it gives is the
-- resource's to decide, in Pickup.OnCollected. Its helpers are in entity.lua.
local api = ...

local Pickup = api.Class('Pickup', { var = 'pickup', extends = 'Object' })
api.EntityClass(Pickup)
local E = api.Entities
-- The longest a pickup takes to come back: a day.
local MAX_RESPAWN = 24 * 60 * 60 * 1000

Pickup:Function('Create', function(model, position, respawnMs)
    local where = 'Pickup.Create'
    model = api.Model(where, 1, model)
    local x, y, z, w = api.Position(where, 2, position)
    respawnMs = api.Arg(where, 3, respawnMs, 'integer?', 'respawnMs')
    if respawnMs ~= nil and (respawnMs < 0 or respawnMs > MAX_RESPAWN) then
        api.Fail('%s: argument 3 (respawnMs) must be from 0 to %d milliseconds, not %d', where, MAX_RESPAWN, respawnMs)
    end
    return api.CreateEntity(where, 'pickup', model, x, y, z, w, respawnMs)
end)

Pickup:Function('Get', function(id)
    local found = api.EntityOf(api.Arg('Pickup.Get', 1, id, 'integer', 'id'))
    return api.Is(found, 'Pickup') and found or nil
end)

Pickup:Function('All', function() return api.EntityList({ pickup = true }) end)

Pickup:Method('IsAvailable', function(self)
    local found = api.State(self)
    return found ~= nil and E('pickup:IsAvailable').available(found.id)
end)

local function taker(ref, player)
    local pickup, who = api.EntityRef(ref), api.Player(player)
    if not api.Is(pickup, 'Pickup') or who == nil then return end
    return pickup, who
end

Pickup:Hook('OnPickingUp', { asks = true, from = taker })
Pickup:Hook('OnCollected', { from = taker })
Pickup:Hook('OnRespawned', { from = function(ref)
    local pickup = api.EntityRef(ref)
    if api.Is(pickup, 'Pickup') then return pickup end
end })
