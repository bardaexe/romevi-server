-- Who brought each vehicle in (a player id), and which are locked to their owner.
local owners = {}
-- Vehicles ghosted (no collisions with other vehicles) in every game.
local ghosted = {}
-- No cars may be brought in this near the spawn (x, y, radius).
local NO_CARS = { x = -1020.0, y = -2730.0, radius = 30.0 }

-- Parked cars, as the resource saved them: the server keeps nothing across restarts.
local function saved()
    return json.decode(GetResourceKvp('parked') or '[]') or {}
end

local function save(list)
    SetResourceKvp('parked', json.encode(list))
end

-- Bring the parked cars back. They stay until deleted (orphan mode 2).
for _, car in ipairs(saved()) do
    local ok, vehicle = pcall(CreateVehicle, car.model, car.x, car.y, car.z, car.heading)
    if ok then
        SetEntityOrphanMode(vehicle, 2)
        if car.locked then SetVehicleDoorsLocked(vehicle, 2) end
    else
        print(('valet: a parked car did not come back: %s'):format(vehicle))
    end
end

-- A car from traffic: refused near the spawn, otherwise its driver owns it.
AddEventHandler('romevi:vehicleProposed', function(proposal)
    local at = proposal.position
    local dx, dy = at[1] - NO_CARS.x, at[2] - NO_CARS.y
    if dx * dx + dy * dy < NO_CARS.radius * NO_CARS.radius then
        CancelEvent()
    end
end)

AddEventHandler('romevi:entityCreated', function(created)
    if type(created.creator) == 'number' then
        owners[created.entity] = created.creator
    end
end)

-- A locked car opens for its owner only.
AddEventHandler('romevi:enteringVehicle', function(entering)
    local owner = owners[entering.vehicle]
    if GetVehicleDoorLockStatus(entering.vehicle) == 2 and owner and owner ~= source then
        CancelEvent()
    end
end)

AddEventHandler('romevi:enteredVehicle', function(entered)
    print(('%s sits in %d (seat %d)'):format(GetPlayerName(source), entered.vehicle, entered.seat))
end)

AddEventHandler('romevi:entityRemoved', function(removed)
    owners[removed.entity] = nil
    ghosted[removed.entity] = nil
end)

-- The vehicle the player sits in, or tells them they are in none.
local function current(player)
    local vehicle = GetVehiclePedIsIn(player)
    if vehicle == 0 then
        print(('%s is in no shared vehicle'):format(GetPlayerName(player)))
        return nil
    end
    return vehicle
end

-- /park: keep this car where it is, across restarts.
RegisterCommand('park', function(player)
    local vehicle = current(player)
    if not vehicle then return end
    local at = GetEntityCoords(vehicle)
    local list = saved()
    list[#list + 1] = {
        model = GetEntityModel(vehicle),
        x = at.x, y = at.y, z = at.z,
        heading = GetEntityHeading(vehicle),
        locked = GetVehicleDoorLockStatus(vehicle) == 2,
    }
    save(list)
    SetEntityOrphanMode(vehicle, 2)
end, false)

-- /lock: lock or unlock the car the player sits in (its owner, or anyone in a parked one).
RegisterCommand('lock', function(player)
    local vehicle = current(player)
    if not vehicle then return end
    local owner = owners[vehicle]
    if owner and owner ~= player then return end
    local locked = GetVehicleDoorLockStatus(vehicle) == 2
    SetVehicleDoorsLocked(vehicle, locked and 1 or 2)
end, false)

-- /ghost: the car the player drives passes through other vehicles, in every game.
RegisterCommand('ghost', function(player)
    local vehicle = current(player)
    if not vehicle or GetPedInVehicleSeat(vehicle, -1) ~= player then return end
    ghosted[vehicle] = not ghosted[vehicle] or nil
    InvokeNative(-1, '_SET_ENTITY_GHOSTED', vehicle, ghosted[vehicle] == true)
end, false)

-- A game that comes near a ghosted car later makes its copy then: ghost it there too.
CreateThread(function()
    while true do
        Wait(2000)
        for vehicle in pairs(ghosted) do
            InvokeNative(-1, '_SET_ENTITY_GHOSTED', vehicle, true)
        end
    end
end)
