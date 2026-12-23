-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Server (3.13): its settings, codes nobody can guess, and its tick.
local api, P = ...
local type, tonumber, mathtype, tointeger = type, tonumber, math.type, math.tointeger

local Server = api.Group('Server')

local TRUE = { ['true'] = true, ['1'] = true, yes = true, on = true }
local FALSE = { ['false'] = true, ['0'] = true, no = true, off = true }

Server:Function('GetSetting', function(name, default)
    api.Arg('Server.GetSetting', 1, name, 'string', 'name')
    local kind = type(default)
    if default ~= nil and kind ~= 'string' and kind ~= 'number' and kind ~= 'boolean' then
        api.Fail('Server.GetSetting: argument 2 (default) must be a string, a number or a boolean, not %s', kind)
    end
    local value = P.setting(name)
    -- The shared world's settings (and sv_maxclients, sv_hostname): what the server uses, its
    -- own default when server.toml does not set one.
    if value == nil and P.worldSetting then value = P.worldSetting(name) end
    if value == nil then return default end
    if kind == 'number' then
        local number = tonumber((value:gsub('^%s+', ''):gsub('%s+$', '')))
        if number == nil then return default end
        if mathtype(default) == 'integer' then return tointeger(number) or number end
        return number + 0.0
    elseif kind == 'boolean' then
        local word = value:lower():gsub('^%s+', ''):gsub('%s+$', '')
        if TRUE[word] then return true end
        if FALSE[word] then return false end
        return default
    end
    return value
end)

-- The bytes of a token when none are asked for, and the most at once.
local TOKEN_BYTES, MAX_TOKEN_BYTES = 16, 64

Server:Function('RandomToken', function(bytes)
    if bytes == nil then bytes = TOKEN_BYTES end
    if mathtype(bytes) ~= 'integer' or bytes < 1 or bytes > MAX_TOKEN_BYTES then
        api.Fail('Server.RandomToken: argument 1 (bytes) must be a whole number from 1 to %d', MAX_TOKEN_BYTES)
    end
    if not P.randomToken then api.Fail('Server.RandomToken: this host has no random source') end
    return P.randomToken(bytes)
end)

Server:Hook('OnTick', { single = true })
