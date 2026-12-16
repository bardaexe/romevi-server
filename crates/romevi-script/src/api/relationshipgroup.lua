-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- RelationshipGroup (3.9): how groups of peds feel about each other. Players are in the group
-- PLAYER. A group is known to the server once a resource made it (Create, or a ped:SetGroup by
-- name); PLAYER always is.
local api, P = ...
local type, ipairs = type, ipairs

local Group = api.Class('RelationshipGroup', { var = 'group', noun = 'relationship group' })
local E = api.Entities
local FEELINGS = { 'companion', 'respect', 'like', 'neutral', 'dislike', 'hate' }
local CODES = {}
for i, feeling in ipairs(FEELINGS) do CODES[feeling] = i - 1 end
local PLAYER = 'PLAYER'

local function make(hash, groupName)
    return Group:Cached(hash, function() return Group:New({ hash = hash, name = groupName }) end)
end

local function nameOf(hash)
    if hash == P.hashOf(PLAYER) then return PLAYER end
    return E('RelationshipGroup').groupName(hash)
end

-- The group of this hash, when the server knows it.
function api.RelationshipGroupOf(hash)
    local groupName = nameOf(hash)
    return groupName and make(hash, groupName) or nil
end

local function create(where, index, groupName)
    if groupName == PLAYER then return make(P.hashOf(PLAYER), PLAYER) end
    local hash, why = E(where).addGroup(groupName)
    if not hash then
        if why == 'limit' then api.Fail('%s: the server has as many relationship groups as it keeps', where) end
        api.Fail('%s: argument %d (name) must be 1 to 64 letters, digits and underscores', where, index)
    end
    return make(hash, groupName)
end

-- A group argument: a RelationshipGroup, or a group's name (made when it is new). Its hash.
function api.RelationshipGroupHash(where, index, value)
    if type(value) == 'string' then return api.Data(create(where, index, value)).hash end
    return api.Data(api.Arg(where, index, value, 'RelationshipGroup', 'group')).hash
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
    return api.RelationshipGroupOf(value & 0xFFFFFFFF)
end)

Group:Property('Name', function(self) return api.Data(self).name end)
Group:Property('Hash', function(self) return api.Data(self).hash end)

local function other(where, value)
    if type(value) == 'string' then
        local found = api.RelationshipGroupOf(P.hashOf(value))
        if found == nil then api.Fail("%s: argument 1 (other) names no group: '%s'", where, value) end
        return api.Data(found).hash
    end
    return api.Data(api.Arg(where, 1, value, 'RelationshipGroup', 'other')).hash
end

Group:Method('SetFeeling', function(self, otherGroup, feeling)
    local where = 'group:SetFeeling'
    local hash = other(where, otherGroup)
    api.Arg(where, 2, feeling, 'string', 'feeling')
    local code = CODES[feeling]
    if code == nil then
        api.Fail("%s: argument 2 (feeling) must be one of '%s', not '%s'", where,
            table.concat(FEELINGS, "', '"), feeling)
    end
    return api.Answer(where, E(where).setFeeling(api.Data(self).hash, hash, code))
end)

Group:Method('GetFeeling', function(self, otherGroup)
    local code = E('group:GetFeeling').feeling(api.Data(self).hash, other('group:GetFeeling', otherGroup))
    return code and FEELINGS[code + 1] or nil
end)

Group:Method('ClearFeeling', function(self, otherGroup)
    local where = 'group:ClearFeeling'
    local hash = other(where, otherGroup)
    local had = E(where).feeling(api.Data(self).hash, hash) ~= nil
    E(where).setFeeling(api.Data(self).hash, hash, nil)
    return had
end)

Group:ToString(function(self) return 'RelationshipGroup ' .. api.Data(self).name end)
Group:Transfer(function(group) return api.Data(group).name end,
    function(groupName) return api.RelationshipGroupOf(P.hashOf(groupName)) end)
