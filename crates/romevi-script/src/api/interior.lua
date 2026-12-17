-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Interior: one of the game's own interiors, named by a place inside it, and its entity sets
-- (the variants of its furnishing the game switches on and off). The server keeps the sets
-- resources changed and every game in the world applies them (`P.setInteriorSet`,
-- `P.interiorSet`: the server's `player/interiors.rs`); without them every call that needs them
-- raises.
local api, P = ...
local type, ipairs, mathtype = type, ipairs, math.type

local Interior = api.Class('Interior', { var = 'interior' })

-- How far from the map's centre a place may be, in metres.
local MAP = 30000
-- The longest entity set name.
local MAX_NAME = 64
local LAST_HASH = 0xFFFFFFFF

local function server(where)
    if not P.setInteriorSet then api.Fail('%s: interiors need the server', where) end
end

-- An entity set's name or 32-bit hash, as the hash.
local function setHash(where, value)
    if type(value) == 'string' then
        if #value < 1 or #value > MAX_NAME then
            api.Fail('%s: argument 1 (set) is a name of 1 to %d bytes', where, MAX_NAME)
        end
        return P.hashOf(value)
    end
    if mathtype(value) ~= 'integer' then api.Arg(where, 1, value, 'string', 'set') end
    if value < -2147483648 or value > LAST_HASH then
        api.Fail('%s: argument 1 (set) is a name or a 32-bit hash', where)
    end
    return value & LAST_HASH
end

local function place(self) return api.Data(self).at end

Interior:Function('At', function(position)
    local where = 'Interior.At'
    if api.Is(position, 'Vector4') then position = position:ToVector3() end
    position = api.AsVector(3, where, 1, position, 'position')
    for _, n in ipairs({ position.x, position.y, position.z }) do
        if n ~= n or n < -MAP or n > MAP then
            api.Fail('%s: argument 1 (position) must be on the map, within %d m of its centre', where, MAP)
        end
    end
    return Interior:New({ at = position })
end)

Interior:Property('Position', place)

Interior:Method('SetEntitySet', function(self, set, on)
    local where = 'interior:SetEntitySet'
    local hash = setHash(where, set)
    api.Arg(where, 2, on, 'boolean', 'on')
    server(where)
    local at = place(self)
    if not P.setInteriorSet(at.x, at.y, at.z, hash, on) then return false, 'limit' end
    return true
end)

Interior:Method('IsEntitySetOn', function(self, set)
    local where = 'interior:IsEntitySetOn'
    local hash = setHash(where, set)
    server(where)
    local at = place(self)
    return P.interiorSet(at.x, at.y, at.z, hash) == true
end)
