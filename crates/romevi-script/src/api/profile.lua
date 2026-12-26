-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- player:GetProfile (3.1.1): some of a player's ROME VI profile, as they choose to share it with
-- this server. It asks through the same queue as the old GetPlayerProfile (classes/profile.rs) and
-- returns a promise of { shared = { field = value }, refused = { field... } }, rejected only when
-- the portal could not be reached.
local api, P = ...
local type, ipairs, tostring = type, ipairs, tostring
local insert, concat = table.insert, table.concat

local Player = api.Extend('Player')
local FIELDS = P.profileFields
-- Those the player decides on before joining; the others every server gets.
local ASKED = { email = true, about = true }

Player:Method('GetProfile', function(self, fields)
    local where = 'player:GetProfile'
    if type(fields) == 'string' then fields = { fields } end
    if type(fields) ~= 'table' or api.ClassOf(fields) then
        api.Fail("%s: argument 1 (fields) must be a list of field names, such as { 'username' }, not %s",
            where, fields == nil and 'nothing' or (api.ClassOf(fields) or type(fields)))
    end
    local names = {}
    for _, name in ipairs(fields) do
        if type(name) ~= 'string' then
            api.Fail('%s: a field is a name, not a %s', where, api.ClassOf(name) or type(name))
        end
        local known = false
        for _, field in ipairs(FIELDS) do known = known or field == name end
        if not known then api.Unknown('A profile', name, FIELDS) end
        if ASKED[name] then api.Permitted(where, name) end
        insert(names, name)
    end
    if #names == 0 then
        api.Fail('%s: ask for one or more of %s', where, concat(FIELDS, ', '))
    end
    local promise = api.NewPromise()
    local why = P.profile(self.Id, names, function(reached, shared, refused)
        if reached then
            api.Resolve(promise, { shared = shared, refused = refused })
        else
            api.Reject(promise, tostring(shared))
        end
    end)
    if why then api.Fail('%s: %s', where, why) end
    return promise
end)
