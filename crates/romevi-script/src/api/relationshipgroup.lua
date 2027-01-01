-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- RelationshipGroup (3.9): how groups of peds feel about each other. Players are in the group
-- PLAYER. A group is known to the server once a resource made it (Create, or a ped:SetGroup by
-- name) or named one of the game's own by its hash; PLAYER always is. A group of the game's
-- own, named by its hash only, has the name ''.
local api, P = ...
local type, ipairs, mathtype = type, ipairs, math.type

local Group = api.Class('RelationshipGroup', { var = 'group', noun = 'relationship group' })
local E = api.Entities
local FEELINGS = { 'companion', 'respect', 'like', 'neutral', 'dislike', 'hate' }
local CODES = {}
for i, feeling in ipairs(FEELINGS) do CODES[feeling] = i - 1 end
local PLAYER = 'PLAYER'
-- The games' own group of other players' stand-ins: no resource's to use.
local OTHER_PLAYERS = 'romevi_other_players'

local function make(hash, groupName)
    return Group:Cached(hash, function() return Group:New({ hash = hash, name = groupName }) end)
end

local function nameOf(hash)
    if hash == P.hashOf(PLAYER) then return PLAYER end
    return E('RelationshipGroup').groupName(hash)
end

local function reserved(hash) return hash == P.hashOf(OTHER_PLAYERS) end

-- The group of this hash, when the server knows it.
function api.RelationshipGroupOf(hash)
    local groupName = nameOf(hash)
    return groupName and make(hash, groupName) or nil
end

-- The group of this hash: the server's, or one of the game's own known by its hash only. Nil
-- for the group of other players' stand-ins.
local function ofHash(hash)
    hash = hash & 0xFFFFFFFF
    if reserved(hash) then return nil end
    return api.RelationshipGroupOf(hash) or make(hash, '')
end

local function create(where, index, groupName)
    if groupName == PLAYER then return make(P.hashOf(PLAYER), PLAYER) end
    local hash, why = E(where).addGroup(groupName)
    if not hash then
        if why == 'limit' then api.Fail('%s: the server has as many relationship groups as it keeps', where) end
        if reserved(P.hashOf(groupName)) then
            api.Fail("%s: argument %d (name) '%s' is the group of other players, which no resource uses",
                where, index, groupName)
        end
        api.Fail('%s: argument %d (name) must be 1 to 64 letters, digits and underscores', where, index)
    end
    return make(hash, groupName)
end

-- A group the server keeps for this resource: one known by its hash only is told to it. Its hash.
local function used(where, index, name, group)
    local state = api.Data(group)
    if state.name ~= '' then return state.hash end
    local ok, why = E(where).addGroupHash(state.hash)
    if not ok then
        if why == 'limit' then api.Fail('%s: the server has as many relationship groups as it keeps', where) end
        api.Fail('%s: argument %d (%s) is the group of other players, which no resource uses', where, index, name)
    end
    return state.hash
end

-- A group argument: a RelationshipGroup, a group's name (made when it is new and `makes`) or a
-- group's 32-bit hash. Its hash; one known by its hash only is told to the server when `keeps`.
local function groupArg(where, index, value, name, makes, keeps)
    if type(value) == 'string' then
        if makes then return api.Data(create(where, index, value)).hash end
        local found = api.RelationshipGroupOf(P.hashOf(value))
        if found == nil then api.Fail("%s: argument %d (%s) names no group: '%s'", where, index, name, value) end
        return api.Data(found).hash
    end
    if mathtype(value) == 'integer' then
        local found = ofHash(value)
        if found == nil then
            api.Fail('%s: argument %d (%s) is the group of other players, which no resource uses', where, index, name)
        end
        return keeps and used(where, index, name, found) or api.Data(found).hash
    end
    local group = api.Arg(where, index, value, 'RelationshipGroup', name)
    return keeps and used(where, index, name, group) or api.Data(group).hash
end

function api.RelationshipGroupHash(where, index, value)
    return groupArg(where, index, value, 'group', true, true)
end

-- The group a ped is in: a group of the game's own it may be in comes by its hash.
function api.RelationshipGroupOfPed(hash)
    return ofHash(hash)
end

Group:Function('Create', function(groupName)
    api.Arg('RelationshipGroup.Create', 1, groupName, 'string', 'name')
    return create('RelationshipGroup.Create', 1, groupName)
end)

Group:Function('Get', function(value)
    if type(value) == 'string' then
        return api.RelationshipGroupOf(P.hashOf(value))
    end
    value = api.Arg('RelationshipGroup.Get', 1, value, 'integer', 'name')
    return ofHash(value)
end)

Group:Property('Name', function(self) return api.Data(self).name end)
Group:Property('Hash', function(self) return api.Data(self).hash end)

local function other(where, value, keeps)
    return groupArg(where, 1, value, 'other', false, keeps)
end

Group:Method('SetFeeling', function(self, otherGroup, feeling)
    local where = 'group:SetFeeling'
    api.Arg(where, 2, feeling, 'string', 'feeling')
    local code = CODES[feeling]
    if code == nil then
        api.Fail("%s: argument 2 (feeling) must be one of '%s', not '%s'", where,
            table.concat(FEELINGS, "', '"), feeling)
    end
    local hash = other(where, otherGroup, true)
    local ok, why, holder = E(where).setFeeling(used(where, 0, 'self', self), hash, code)
    if why == 'held' then return false, 'held', holder end
    return api.Answer(where, ok, why)
end)

Group:Method('GetFeeling', function(self, otherGroup)
    local code = E('group:GetFeeling').feeling(api.Data(self).hash, other('group:GetFeeling', otherGroup))
    return code and FEELINGS[code + 1] or nil
end)

Group:Method('ClearFeeling', function(self, otherGroup)
    local where = 'group:ClearFeeling'
    local hash = other(where, otherGroup)
    local had = E(where).feeling(api.Data(self).hash, hash) ~= nil
    local ok, why, holder = E(where).setFeeling(api.Data(self).hash, hash, nil)
    if why == 'held' then return false, 'held', holder end
    return had and ok
end)

Group:ToString(function(self)
    local state = api.Data(self)
    if state.name == '' then return ('RelationshipGroup 0x%08X'):format(state.hash) end
    return 'RelationshipGroup ' .. state.name
end)
-- A group crosses by its name, or by its hash when it has none.
Group:Transfer(function(group)
    local state = api.Data(group)
    return state.name ~= '' and state.name or state.hash
end, function(value)
    if mathtype(value) == 'integer' then return ofHash(value) end
    return api.RelationshipGroupOf(P.hashOf(value))
end)
