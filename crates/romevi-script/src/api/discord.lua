-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Discord (3.27): what a player's Discord profile shows while they play here. A presence is one
-- table; a resource sets one for everyone and one per player, and the server merges them
-- (presence.rs): everyone's first, then the player's own, across resources in name order.
local api, P = ...
local type, pairs, ipairs, tostring = type, pairs, ipairs, tostring
local mathtype, floor, tointeger = math.type, math.floor, math.tointeger

local Discord = api.Group('Discord')

local KEYS = { 'appId', 'details', 'state', 'largeImage', 'largeText', 'smallImage', 'smallText', 'buttons' }

local function playerId(where, value)
    if api.Is(value, 'Player') then return value.Id end
    if mathtype(value) == 'float' and value == floor(value) then value = tointeger(value) end
    if mathtype(value) ~= 'integer' or value < 1 then
        api.Fail("%s: argument 1 (player) must be a Player or a player's id, not %s", where,
            value == nil and 'nothing' or (api.ClassOf(value) or tostring(value)))
    end
    return value
end

local function presence(where, index, value)
    api.Arg(where, index, value, 'table', 'presence')
    if api.ClassOf(value) then
        api.Fail('%s: argument %d (presence) must be a table, not a %s', where, index, api.ClassOf(value))
    end
    for key in pairs(value) do
        local known = false
        for _, allowed in ipairs(KEYS) do known = known or key == allowed end
        if not known then api.Unknown('A presence', key, KEYS) end
    end
    return value
end

local function set(where, target, value)
    local done, why = P.presence(target, value)
    if why then api.Fail('%s: %s', where, why) end
    return done
end

Discord:Function('SetPresence', function(player, value)
    local id = playerId('Discord.SetPresence', player)
    return set('Discord.SetPresence', id, presence('Discord.SetPresence', 2, value))
end)

Discord:Function('SetDefaultPresence', function(value)
    set('Discord.SetDefaultPresence', -1, presence('Discord.SetDefaultPresence', 1, value))
end)

Discord:Function('ClearPresence', function(player)
    return set('Discord.ClearPresence', playerId('Discord.ClearPresence', player), nil)
end)

Discord:Function('ClearDefaultPresence', function()
    set('Discord.ClearDefaultPresence', -1, nil)
end)
