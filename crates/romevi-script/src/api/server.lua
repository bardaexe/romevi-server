-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Server (3.13): its settings, and its tick.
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
    -- own default when server.cfg does not set one.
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

Server:Hook('OnTick', { single = true })
