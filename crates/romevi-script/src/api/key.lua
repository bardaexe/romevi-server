-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Key (3.28) on the server: a key watched in every player's game. The first handler for a key
-- starts ROME VI's own in-game function that watches it (romevi:keys) for everyone, now and
-- later; its reports fire 'Key.OnPressed <code>' and 'Key.OnReleased <code>' with the player
-- (ingamefunction.lua). In a game, Key is ingame/api.lua's.
local api, P = ...
local tostring = tostring

local Key = api.Group('Key')

-- Group id -> the key's code, for the reports.
api.KeyGroups = api.KeyGroups or {}
local watched = {}   -- code -> group id

local function watch(where, value)
    local code, why = P.keyCode(value)
    if not code then api.Fail('%s: %s', where, why) end
    if not watched[code] then
        local group = P.fnEveryone('romevi:keys', { key = code })
        watched[code] = group
        api.KeyGroups[group] = code
    end
    return tostring(code)
end

Key:Hook('OnPressed', { key = function(value) return watch('Key.OnPressed', value) end })
Key:Hook('OnReleased', { key = function(value) return watch('Key.OnReleased', value) end })
