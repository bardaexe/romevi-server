-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Textures: which of the game's textures show a texture a resource streams (`stream/*.dds`)
-- instead. The server keeps one map for the world and sends it to every game, a joining one
-- too (`P.textureReplace`, `P.textureRestore`, `P.textureReplacement`,
-- `P.textureReplacements`); a resource's replacements go when it stops.
local api, P = ...
local mathtype, type = math.type, type

local Textures = api.Group('Textures')

-- The most bytes a texture's name may have.
local MAX_NAME = 128

local function texture(where, index, value, what)
    api.Arg(where, index, value, 'string', what)
    if #value < 1 or #value > MAX_NAME then
        api.Fail('%s: argument %d (%s) must be 1 to %d bytes, not %d', where, index, what,
            MAX_NAME, #value)
    end
    return value
end

-- An original: a texture's name, or its 64-bit key as an integer.
local function original(where, value)
    if mathtype(value) == 'integer' then return value end
    if type(value) ~= 'string' then
        api.Fail("%s: argument 1 (original) must be a texture's name or its key (an integer)",
            where)
    end
    return P.textureKey(texture(where, 1, value, 'original'))
end

Textures:Function('Replace', function(of, by)
    local key = original('Textures.Replace', of)
    local name = texture('Textures.Replace', 2, by, 'texture')
    if not P.textureReplace then return false end
    local ok, why = P.textureReplace(key, name)
    if not ok then print(('Textures.Replace: %s'):format(why)) end
    return ok
end)

Textures:Function('Restore', function(of)
    local key = original('Textures.Restore', of)
    if not P.textureRestore then return false end
    return P.textureRestore(key)
end)

Textures:Function('GetReplacement', function(of)
    local key = original('Textures.GetReplacement', of)
    if not P.textureReplacement then return nil end
    return P.textureReplacement(key)
end)

Textures:Function('GetReplacements', function()
    if not P.textureReplacements then return {} end
    return P.textureReplacements()
end)
