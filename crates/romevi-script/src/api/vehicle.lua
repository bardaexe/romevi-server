-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Vehicle (3.3): a shared vehicle, an Entity. Every game within range shows it; the game of its
-- driver simulates it. Its helpers are in entity.lua.
local api, P = ...
local type, pairs, ipairs = type, pairs, ipairs
local mathtype, tostring = math.type, tostring

-- Car radios (romevi_session::radio): nothing known (the games' own), off (the hash of the
-- game's name 'OFF'), the server's station, and the largest 32-bit hash.
local RADIO_UNKNOWN, RADIO_OFF, RADIO_SERVER = 0, 125735237, 4294967295
local LAST_HASH = 4294967295
-- A number plate (romevi_session::plate): 1 to 8 printable ASCII characters (space to '~').
local MAX_PLATE = 8
-- The parts a condition names (romevi_session::condition): each list and how many there are.
local PARTS = { { 'doorsOff', 32 }, { 'tyresBurst', 6 }, { 'windowsGone', 12 } }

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

Vehicle:Function('GetUpgrades', function(model)
    return P.vehicleUpgrades(api.Model('Vehicle.GetUpgrades', 1, model))
end)

Vehicle:Function('SetProposalAllowed', function(model, allowed)
    local where = 'Vehicle.SetProposalAllowed'
    model = api.Model(where, 1, model)
    api.Arg(where, 2, allowed, 'boolean', 'allowed')
    if P.proposalModel then P.proposalModel(model, allowed) end
    return true
end)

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

reader('IsEngineLocked', 'engineLocked', false)

Vehicle:Method('SetEngineLocked', function(self, locked)
    local where = 'vehicle:SetEngineLocked'
    api.Arg(where, 1, locked, 'boolean', 'locked')
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setEngineLocked(found.id, locked))
end)

-- What a resource turns on or off: its reader, its setter and the server's primitives for them.
for _, flag in ipairs({
    { 'IsFireproof', 'fireproof', 'SetFireproof', 'setFireproof' },
    { 'IsFrozen', 'vehicleFrozen', 'SetFrozen', 'setVehicleFrozen' },
    { 'IsInvincible', 'vehicleInvincible', 'SetInvincible', 'setVehicleInvincible' },
    { 'IsAlarmOn', 'vehicleAlarm', 'SetAlarm', 'setVehicleAlarm' },
}) do
    local where, set = 'vehicle:' .. flag[3], flag[4]
    reader(flag[1], flag[2], false)
    Vehicle:Method(flag[3], function(self, on)
        api.Arg(where, 1, on, 'boolean', 'on')
        local found = api.State(self)
        if not found then return false, 'gone' end
        return api.Answer(where, E(where)[set](found.id, on))
    end)
end

-- How a vehicle drives, in whole percent of what its model does: each part's least and most
-- (romevi_session::handling).
local HANDLING = {
    power = { 0, 200 },
    topSpeed = { -90, 100 },
    grip = { -100, 100 },
}

Vehicle:Method('GetHandling', function(self)
    local found = api.State(self)
    if not found then return nil end
    local power, topSpeed, grip = E('vehicle:GetHandling').vehicleHandling(found.id)
    return { power = power, topSpeed = topSpeed, grip = grip }
end)

Vehicle:Method('SetHandling', function(self, handling)
    local where = 'vehicle:SetHandling'
    handling = api.Arg(where, 1, handling, 'table?', 'handling') or {}
    for key in pairs(handling) do
        if not HANDLING[key] then api.Unknown('A handling option', key, { 'power', 'topSpeed', 'grip' }) end
    end
    local whole = {}
    for key, limits in pairs(HANDLING) do
        local percent = handling[key] or 0
        whole[key] = math.floor(api.Number(where, 1, percent, limits[1], limits[2], 'handling.' .. key) + 0.5)
    end
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setVehicleHandling(found.id, whole.power, whole.topSpeed, whole.grip))
end)

-- A vehicle's dirt (romevi_session::entity::DIRT_STEPS): the game's level, 0.0 clean to 1.0.
reader('GetDirt', 'dirt', nil)

Vehicle:Method('SetDirt', function(self, level)
    local where = 'vehicle:SetDirt'
    level = api.Number(where, 1, level, 0, 1, 'level')
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setDirt(found.id, level))
end)

-- What is in a vehicle's tank (romevi_session::fuel::FUEL_STEPS): 0.0 empty to 1.0 full.
reader('GetFuel', 'fuel', nil)

Vehicle:Method('SetFuel', function(self, level)
    local where = 'vehicle:SetFuel'
    level = api.Number(where, 1, level, 0, 1, 'level')
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setFuel(found.id, level))
end)

-- A vehicle's number plate: a resource's, or the one the game made, read back.
reader('GetPlate', 'plate', nil)

-- A plate's text, checked, in capitals.
function api.Plate(where, index, text, name)
    text = api.Arg(where, index, text, 'string', name):upper()
    if #text < 1 or #text > MAX_PLATE or text:find('[^ -~]') then
        api.Fail("%s: argument %d (%s) must be 1 to %d letters, digits, spaces or other printable ASCII characters, not '%s'",
            where, index, name, MAX_PLATE, text)
    end
    return text
end

Vehicle:Method('SetPlate', function(self, text)
    local where = 'vehicle:SetPlate'
    text = api.Plate(where, 1, text, 'text')
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setPlate(found.id, text))
end)

-- A vehicle's broken parts: lists of the game's part numbers here, a bit each in the primitives.
local function partNumbers(mask, count)
    local list = {}
    for n = 0, count - 1 do
        if mask & (1 << n) ~= 0 then list[#list + 1] = n end
    end
    return list
end

local function partMask(where, list, name, count)
    if list == nil then return 0 end
    if type(list) ~= 'table' then
        api.Fail('%s: %s must be a list of part numbers, not a %s', where, name, type(list))
    end
    api.WholeList(where, name, list)
    local mask = 0
    for _, n in ipairs(list) do
        if mathtype(n) ~= 'integer' or n < 0 or n >= count then
            api.Fail('%s: %s may name the numbers 0 to %d, not %s', where, name, count - 1, tostring(n))
        end
        mask = mask | (1 << n)
    end
    return mask
end

-- The three lists of a condition as masks, those left out as `before` has them; and back.
function api.BrokenParts(where, condition, before)
    local masks = {}
    for i, part in ipairs(PARTS) do
        local list = condition[part[1]]
        masks[i] = list == nil and before[i] or partMask(where, list, part[1], part[2])
    end
    return masks
end

function api.BrokenLists(condition, masks)
    for i, part in ipairs(PARTS) do condition[part[1]] = partNumbers(masks[i], part[2]) end
    return condition
end

Vehicle:Method('GetCondition', function(self)
    local masks = { 0, 0, 0 }
    local found = api.State(self)
    if found then masks = { E('vehicle:GetCondition').condition(found.id) } end
    return api.BrokenLists({}, masks)
end)

Vehicle:Method('SetCondition', function(self, condition)
    local where = 'vehicle:SetCondition'
    api.Arg(where, 1, condition, 'table', 'condition')
    local masks, known = api.BrokenParts(where, condition, { 0, 0, 0 }), {}
    for _, part in ipairs(PARTS) do known[part[1]] = true end
    for key in pairs(condition) do
        if not known[key] then
            api.Fail('%s: a condition has doorsOff, tyresBurst and windowsGone, not %s', where, tostring(key))
        end
    end
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setCondition(found.id, masks[1], masks[2], masks[3]))
end)

Vehicle:Method('Repair', function(self)
    local where = 'vehicle:Repair'
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).repair(found.id))
end)

-- The most rounds the server keeps of one kind (world/ammo).
local MAX_ROUNDS = 9999

Vehicle:Method('GetWeaponAmmo', function(self, weapon)
    weapon = api.Weapon('vehicle:GetWeaponAmmo', 1, weapon)
    local found = api.State(self)
    return found and E('vehicle:GetWeaponAmmo').weaponAmmo(found.id, weapon) or nil
end)

Vehicle:Method('SetWeaponAmmo', function(self, weapon, rounds)
    local where = 'vehicle:SetWeaponAmmo'
    weapon = api.Weapon(where, 1, weapon)
    rounds = api.Arg(where, 2, rounds, 'integer?', 'rounds')
    if rounds ~= nil and (rounds < 0 or rounds > MAX_ROUNDS) then
        api.Fail('%s: argument 2 (rounds) must be 0 to %d, or nil for no end of them, not %d', where,
            MAX_ROUNDS, rounds)
    end
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setWeaponAmmo(found.id, weapon, rounds))
end)

reader('IsLocked', 'locked', false)

Vehicle:Method('SetLocked', function(self, locked)
    api.Arg('vehicle:SetLocked', 1, locked, 'boolean', 'locked')
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer('vehicle:SetLocked', E('vehicle:SetLocked').setLocked(found.id, locked))
end)

reader('IsEmergency', 'emergency', false)

Vehicle:Method('SetEmergency', function(self, on)
    api.Arg('vehicle:SetEmergency', 1, on, 'boolean', 'on')
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer('vehicle:SetEmergency', E('vehicle:SetEmergency').setEmergency(found.id, on))
end)

Vehicle:Method('GetRadioStation', function(self)
    local found = api.State(self)
    if not found then return nil end
    local station = E('vehicle:GetRadioStation').radio(found.id)
    if station == nil or station == RADIO_UNKNOWN then return nil end
    if station == RADIO_OFF then return 'off' end
    if station == RADIO_SERVER then return 'server' end
    return station
end)

Vehicle:Method('SetRadioStation', function(self, station)
    local where = 'vehicle:SetRadioStation'
    local key
    if station == nil then
        key = RADIO_UNKNOWN
    elseif station == 'server' then
        key = RADIO_SERVER
    elseif station == 'off' then
        key = RADIO_OFF
    elseif type(station) == 'string' then
        if station == '' then api.Fail('%s: argument 1 (station) must not be empty', where) end
        key = P.hashOf(station)
    else
        key = api.Arg(where, 1, station, 'integer', 'station')
        if key < -2147483648 or key > LAST_HASH then
            api.Fail('%s: argument 1 (station) is a name or a 32-bit hash, not %d', where, key)
        end
        if key < 0 then key = key + 4294967296 end
        if key == RADIO_UNKNOWN or key == RADIO_SERVER then
            api.Fail("%s: argument 1 (station) is a station's hash, not %d", where, key)
        end
    end
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setRadio(found.id, key))
end)

Vehicle:Method('Destroy', function(self)
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer('vehicle:Destroy', E('vehicle:Destroy').destroy(found.id))
end)

reader('IsDestroyed', 'destroyed', false)

-- Doors ------------------------------------------------------------------------------------

-- The game's door numbers (romevi_session::entity::door): 0 to 31.
local LAST_DOOR = 31

local function doorArg(where, door)
    door = api.Arg(where, 1, door, 'integer', 'door')
    if door < 0 or door > LAST_DOOR then
        api.Fail('%s: argument 1 (door) must be from 0 to %d, not %d', where, LAST_DOOR, door)
    end
    return door
end

Vehicle:Method('IsDoorOpen', function(self, door)
    local where = 'vehicle:IsDoorOpen'
    door = doorArg(where, door)
    local found = api.State(self)
    if not found then return false end
    return E(where).doorOpen(found.id, door)
end)

Vehicle:Method('GetOpenDoors', function(self)
    local found = api.State(self)
    if not found then return {} end
    return E('vehicle:GetOpenDoors').openDoors(found.id)
end)

Vehicle:Method('SetDoorOpen', function(self, door, open)
    local where = 'vehicle:SetDoorOpen'
    door = doorArg(where, door)
    api.Arg(where, 2, open, 'boolean', 'open')
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setDoorOpen(found.id, door, open))
end)

-- Parts ------------------------------------------------------------------------------------

local MAX_PARTS = 256
-- The game's shop item of a part or a version carries one of these before the key's own name.
local SHOP_PREFIXES = { 'vehiclemod_', 'vehiclepreset_' }

-- A version or a part: the game's name for it (with or without its shop prefix), or its 32-bit
-- hash.
local function lookHash(where, index, value, name)
    if type(value) == 'string' then
        if value == '' then api.Fail('%s: argument %d (%s) must not be empty', where, index, name) end
        local lower = value:lower()
        for _, prefix in ipairs(SHOP_PREFIXES) do
            if lower:sub(1, #prefix) == prefix and #lower > #prefix then
                value = value:sub(#prefix + 1)
                break
            end
        end
        return P.hashOf(value)
    end
    value = api.Arg(where, index, value, 'integer', name)
    if value == 0 then api.Fail('%s: argument %d (%s) must not be 0', where, index, name) end
    return value & 0xFFFFFFFF
end

-- A table of a version and parts (VehicleParts), checked: the version's hash (0: none given)
-- and the parts' hashes, each once.
function api.VehicleParts(where, index, look)
    api.Arg(where, index, look, 'table', 'parts')
    for key in pairs(look) do
        if key ~= 'preset' and key ~= 'parts' then api.Unknown('A vehicle parts option', key, { 'preset', 'parts' }) end
    end
    local preset = look.preset ~= nil and lookHash(where, index, look.preset, 'preset') or 0
    local parts, seen = {}, {}
    for i, part in ipairs(api.Arg(where, index, look.parts, 'table?', 'parts') or {}) do
        local hash = lookHash(where, index, part, 'parts')
        if not seen[hash] then
            seen[hash] = true
            parts[#parts + 1] = hash
        end
        if i > MAX_PARTS then api.Fail('%s: at most %d parts', where, MAX_PARTS) end
    end
    return preset, parts
end

Vehicle:Method('SetParts', function(self, look)
    local where = 'vehicle:SetParts'
    local preset, parts = api.VehicleParts(where, 1, look)
    if preset == 0 and #parts == 0 then
        api.Fail('%s: give a preset or a part (ClearParts takes them away)', where)
    end
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setLook(found.id, preset, parts))
end)

Vehicle:Method('GetParts', function(self)
    local found = api.State(self)
    if not found then return nil end
    local preset, parts = E('vehicle:GetParts').look(found.id)
    if preset == nil then return nil end
    return { preset = preset, parts = parts }
end)

Vehicle:Method('ClearParts', function(self)
    local where = 'vehicle:ClearParts'
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setLook(found.id, 0, {}))
end)

-- A list of parts for AddParts and RemoveParts: their hashes, each once.
local function partList(where, parts)
    local _, hashes = api.VehicleParts(where, 1, { parts = api.Arg(where, 1, parts, 'table', 'parts') })
    if #hashes == 0 then api.Fail('%s: give a part', where) end
    return hashes
end

Vehicle:Method('AddParts', function(self, parts)
    local where = 'vehicle:AddParts'
    parts = partList(where, parts)
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).changeParts(found.id, parts, {}))
end)

Vehicle:Method('RemoveParts', function(self, parts)
    local where = 'vehicle:RemoveParts'
    parts = partList(where, parts)
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).changeParts(found.id, {}, parts))
end)

Vehicle:Method('GetAllParts', function(self)
    local found = api.State(self)
    if not found then return nil end
    return E('vehicle:GetAllParts').allParts(found.id)
end)

-- Paint ------------------------------------------------------------------------------------

Vehicle:Function('GetPaints', function(field)
    api.Arg('Vehicle.GetPaints', 1, field, 'string', 'field')
    local paints = P.vehiclePaints(field)
    if not paints then api.Unknown('A field of a paint', field, P.vehiclePaintFields()) end
    return paints
end)

-- Everything on a vehicle, or what resources gave it before a game read the rest.
local function knownParts(primitives, id)
    local all = primitives.allParts(id)
    if all then return all end
    local _, given = primitives.look(id)
    return given or {}
end

Vehicle:Method('SetPaint', function(self, paint)
    local where = 'vehicle:SetPaint'
    api.Arg(where, 1, paint, 'table', 'paint')
    if next(paint) == nil then api.Fail('%s: give something to paint', where) end
    local known = {}
    for _, field in ipairs(P.vehiclePaintFields()) do known[field] = true end
    for field, name in pairs(paint) do
        if not known[field] then api.Unknown('A field of a paint', field, P.vehiclePaintFields()) end
        if name ~= false and type(name) ~= 'string' then
            api.Fail("%s: %s must be the name of a paint, or false for none", where, field)
        end
    end
    local found = api.State(self)
    if not found then return false, 'gone' end
    local primitives = E(where)
    local on, off, wrong = P.vehicleRepaint(knownParts(primitives, found.id), paint)
    if wrong then
        api.Fail("%s: the game has no %s '%s' (Vehicle.GetPaints('%s') lists them)", where, wrong, paint[wrong], wrong)
    end
    return api.Answer(where, primitives.changeParts(found.id, on, off))
end)

Vehicle:Method('GetPaint', function(self)
    local found = api.State(self)
    if not found then return nil end
    return P.vehiclePaintOf(knownParts(E('vehicle:GetPaint'), found.id))
end)

-- A layer of livery: 1 when none is given.
local LIVERY_LAYERS = 2
local function liveryLayer(where, index, layer)
    layer = api.Arg(where, index, layer, 'integer?', 'layer') or 1
    if layer < 1 or layer > LIVERY_LAYERS then
        api.Fail('%s: argument %d (layer) must be from 1 to %d', where, index, LIVERY_LAYERS)
    end
    return layer
end

Vehicle:Method('SetLivery', function(self, livery, layer)
    local where = 'vehicle:SetLivery'
    local part = livery ~= nil and lookHash(where, 1, livery, 'livery') or nil
    layer = liveryLayer(where, 2, layer)
    local found = api.State(self)
    if not found then return false, 'gone' end
    return api.Answer(where, E(where).setLivery(found.id, layer, part))
end)

Vehicle:Method('GetLivery', function(self, layer)
    layer = liveryLayer('vehicle:GetLivery', 1, layer)
    local found = api.State(self)
    if not found then return nil end
    return E('vehicle:GetLivery').livery(found.id, layer)
end)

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

Vehicle:Hook('OnPlateChanged', { from = function(ref, plate, previous)
    local vehicle = vehicleOf(ref)
    if vehicle == nil or type(plate) ~= 'string' then return end
    return vehicle, plate, previous
end })

Vehicle:Hook('OnPartsChanged', { from = function(ref, player, changes)
    local vehicle, who = vehicleOf(ref), api.Player(player)
    if vehicle == nil or who == nil or type(changes) ~= 'table' then return end
    return vehicle, who, changes
end })

Vehicle:Hook('OnFilledUp', { from = function(ref, player, fillUp)
    local vehicle, who = vehicleOf(ref), api.Player(player)
    if vehicle == nil or who == nil or type(fillUp) ~= 'table' then return end
    return vehicle, who, fillUp
end })

Vehicle:Hook('OnConditionChanged', { from = function(ref, condition, previous)
    local vehicle = vehicleOf(ref)
    if vehicle == nil or type(condition) ~= 'table' then return end
    return vehicle, condition, previous
end })

Vehicle:Hook('OnAlarmChanged', { from = function(ref, on, reason, player)
    local vehicle = vehicleOf(ref)
    if vehicle == nil or type(on) ~= 'boolean' then return end
    return vehicle, on, reason, api.Player(player)
end })
