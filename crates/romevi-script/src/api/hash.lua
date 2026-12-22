-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Hash (3.21): the game's numbers for names.
local api, P = ...

local Hash = api.Group('Hash')

local function name(where, value)
    value = api.Arg(where, 1, value, 'string', 'name')
    if value == '' then api.Fail('%s: argument 1 (name) must not be empty', where) end
    return value
end

Hash:Function('Of', function(value) return P.hashOf(name('Hash.Of', value)) end)
Hash:Function('Model', function(value) return P.modelKey(name('Hash.Model', value)) end)
Hash:Function('Texture', function(value) return P.textureKey(name('Hash.Texture', value)) end)
