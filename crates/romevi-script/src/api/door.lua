-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Door (3.8): a door of the map that the server keeps locked or unlocked, and can hold open or
-- shut, for everyone. A resource names its doors; the names are its own (the server knows a door by a hash of the
-- resource's name and the door's). Its helpers are in entity.lua.
local api, P = ...
local pairs, sort = pairs, table.sort

local Door = api.Class('Door', { var = 'door' })
-- entity.lua runs after this file: its helpers are looked up when called.
local function E(where) return api.Entities(where) end
local doors = {}   -- name -> Door, this resource's

local function name(where, value)
    api.Arg(where, 1, value, 'string', 'name')
    if #value < 1 or #value > 64 then
        api.Fail('%s: argument 1 (name) must be 1 to 64 bytes, not %d', where, #value)
    end
    return value
end

local function hash(doorName) return P.hashOf('door:' .. P.name .. ':' .. doorName) end

-- Whether the server still has this door (it goes when its resource stops).
local function present(door)
    local state = api.Data(door)
    return doors[state.name] == door and E('Door').doorLocked(state.hash) ~= nil
end

Door:Function('Add', function(doorName, model, position)
    local where = 'Door.Add'
    doorName = name(where, doorName)
    model = api.Model(where, 2, model)
    local x, y, z = api.Position(where, 3, position)
    local id = hash(doorName)
    local ok, why = E(where).addDoor(id, model, x, y, z)
    if not ok then
        if why == 'taken' then api.Fail("%s: another resource has the door named '%s'", where, doorName) end
        if why == 'limit' then api.Fail('%s: the server or this resource is at its entity limit', where) end
        api.Fail('%s: the place is off the map, or the model is not one', where)
    end
    local door = doors[doorName]
    if door == nil then
        door = Door:New({ name = doorName, hash = id })
        doors[doorName] = door
    end
    return door
end)

Door:Function('Get', function(doorName)
    local door = doors[name('Door.Get', doorName)]
    if door and present(door) then return door end
    return nil
end)

Door:Function('All', function()
    local names = {}
    for doorName, door in pairs(doors) do
        if present(door) then names[#names + 1] = doorName end
    end
    sort(names)
    local list = {}
    for i, doorName in ipairs(names) do list[i] = doors[doorName] end
    return list
end)

Door:Property('Name', function(self) return api.Data(self).name end)

Door:Method('IsLocked', function(self)
    return present(self) and E('door:IsLocked').doorLocked(api.Data(self).hash) == true
end)

Door:Method('SetLocked', function(self, locked)
    api.Arg('door:SetLocked', 1, locked, 'boolean', 'locked')
    if not present(self) then return false, 'gone' end
    return api.Answer('door:SetLocked', E('door:SetLocked').lockDoor(api.Data(self).hash, locked))
end)

-- The longest a door may take, in seconds (romevi_session::held_door::LONGEST_MS), and a door's
-- whole way in percent.
local LONGEST_SECONDS, MS_PER_SECOND, WIDE = 60, 1000, 100

Door:Method('GetOpen', function(self)
    if not present(self) then return nil end
    local percent = E('door:GetOpen').doorHeld(api.Data(self).hash)
    return percent and percent / WIDE or nil
end)

Door:Method('SetOpen', function(self, open, options)
    local where = 'door:SetOpen'
    if type(open) == 'boolean' then open = open and 1 or 0 end
    if open ~= nil then open = api.Number(where, 1, open, -1, 1, 'open') end
    options = api.Arg(where, 2, options, 'table?', 'options') or {}
    for key in pairs(options) do
        if key ~= 'seconds' then api.Unknown('A door option', key, { 'seconds' }) end
    end
    local seconds = options.seconds
    if seconds ~= nil then seconds = api.Number(where, 2, seconds, 0, LONGEST_SECONDS, 'options.seconds') end
    if not present(self) then return false, 'gone' end
    return api.Answer(where, E(where).holdDoor(api.Data(self).hash,
        open and math.floor(open * WIDE + 0.5), seconds and math.floor(seconds * MS_PER_SECOND + 0.5)))
end)

Door:Method('Remove', function(self)
    if not present(self) then return false end
    local state = api.Data(self)
    doors[state.name] = nil
    return E('door:Remove').removeDoor(state.hash)
end)

Door:ToString(function(self) return 'Door ' .. api.Data(self).name end)
