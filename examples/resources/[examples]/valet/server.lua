-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Who brought each vehicle in, and which are ghosted (no collisions with other vehicles) in
-- every game.
local owners = {}   -- vehicle -> player
local ghosted = {}  -- vehicle -> true
-- No cars may be brought in this near the spawn.
local NO_CARS = { at = Vector3(-1020.0, -2730.0, 20.0), radius = 30.0 }

-- Parked cars, as the resource saved them: the server keeps nothing across restarts.
local function saved()
    return Storage.Get('parked') or {}
end

local function save(list)
    Storage.Set('parked', list)
end

-- Bring the parked cars back. They stay until deleted.
for _, car in ipairs(saved()) do
    local ok, vehicle = pcall(Vehicle.Create, car.model, Vector3(car.x, car.y, car.z), car.heading)
    if ok then
        vehicle:SetLifetime('forever')
        if car.locked then vehicle:SetLocked(true) end
    else
        print(('valet: a parked car did not come back: %s'):format(vehicle))
    end
end

-- A car from traffic: refused near the spawn, otherwise its driver owns it.
Vehicle.OnProposed(function(player, proposal)
    local dx, dy = proposal.position.x - NO_CARS.at.x, proposal.position.y - NO_CARS.at.y
    if dx * dx + dy * dy < NO_CARS.radius * NO_CARS.radius then
        return false
    end
end)

-- The creator is a player, or the name of the resource that made it.
Entity.OnCreated(function(entity, creator)
    if creator ~= nil and type(creator) ~= 'string' then
        owners[entity] = creator
    end
end)

-- A locked car opens for its owner only.
Vehicle.OnEntering(function(vehicle, player)
    local owner = owners[vehicle]
    if vehicle:IsLocked() and owner and owner ~= player then
        return false
    end
end)

Vehicle.OnEntered(function(vehicle, player, seat)
    print(('%s sits in %s (seat %d)'):format(player.Name, tostring(vehicle), seat))
end)

Entity.OnRemoved(function(entity)
    owners[entity] = nil
    ghosted[entity] = nil
end)

-- The vehicle the player sits in, or tells them they are in none.
local function current(player)
    local vehicle = player:GetVehicle()
    if not vehicle then
        print(('%s is in no shared vehicle'):format(player.Name))
    end
    return vehicle
end

-- /park: keep this car where it is, across restarts.
Command.Register('park', function(player)
    if not player then return end
    local vehicle = current(player)
    if not vehicle then return end
    local at = vehicle:GetPosition()
    local list = saved()
    list[#list + 1] = {
        model = vehicle.Model,
        x = at.x, y = at.y, z = at.z,
        heading = vehicle:GetHeading(),
        locked = vehicle:IsLocked(),
    }
    save(list)
    vehicle:SetLifetime('forever')
end, { help = 'Keep the car you sit in where it is, across restarts' })

-- /lock: lock or unlock the car the player sits in (its owner, or anyone in a parked one).
Command.Register('lock', function(player)
    if not player then return end
    local vehicle = current(player)
    if not vehicle then return end
    local owner = owners[vehicle]
    if owner and owner ~= player then return end
    vehicle:SetLocked(not vehicle:IsLocked())
end, { help = 'Lock or unlock the car you sit in' })

-- Ghost a vehicle, or stop, in the game of every player here.
local function ghost(vehicle, on)
    for _, player in ipairs(Player.All()) do
        player.Native.Entity._SET_ENTITY_GHOSTED(vehicle, on)
    end
end

-- /ghost: the car the player drives passes through other vehicles, in every game.
Command.Register('ghost', function(player)
    if not player then return end
    local vehicle = current(player)
    if not vehicle or vehicle:GetOccupant(-1) ~= player then return end
    ghosted[vehicle] = not ghosted[vehicle] or nil
    ghost(vehicle, ghosted[vehicle] == true)
end, { help = 'Let the car you drive pass through other vehicles' })

-- A game that comes near a ghosted car later makes its copy then: ghost it there too.
Timer.Every(2000, function()
    for vehicle in pairs(ghosted) do
        ghost(vehicle, true)
    end
end)
