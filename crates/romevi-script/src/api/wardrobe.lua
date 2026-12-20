-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Wardrobe (3.39): what a ped model can wear, by category, the other colours of its pieces, and
-- the game's outfits for it, from the server's own table. Everything returns at once. The server
-- registers the primitives (crates/romevi-server/src/resources/api/wardrobe.rs):
-- P.wardrobeCategories(model), P.wardrobePieces(model, category, ownOnly),
-- P.wardrobeOutfits(model), P.wardrobeCategory(piece) and P.wardrobeVariants(model, piece).
local api, P = ...
local type, tostring, mathtype = type, tostring, math.type

local Wardrobe = api.Group('Wardrobe')

local function server(where)
    if not P.wardrobePieces then api.Fail('%s: the wardrobe table needs the server', where) end
end

-- A category or a piece: a name (its hash is taken) or a 32-bit hash.
local function hash(where, index, value, name)
    if type(value) == 'string' and value ~= '' then return P.hashOf(value) end
    if mathtype(value) == 'integer' then return value & 0xFFFFFFFF end
    api.Fail("%s: argument %d (%s) must be a name or a 32-bit hash, not %s", where, index, name,
        type(value) == 'string' and "''" or tostring(value))
end

Wardrobe:Function('GetCategories', function(model)
    local where = 'Wardrobe.GetCategories'
    model = api.Model(where, 1, model)
    server(where)
    return P.wardrobeCategories(model)
end)

Wardrobe:Function('GetPieces', function(model, category, options)
    local where = 'Wardrobe.GetPieces'
    model = api.Model(where, 1, model)
    category = hash(where, 2, category, 'category')
    api.Arg(where, 3, options, 'table?', 'options')
    local own = false
    if options ~= nil then
        for key in pairs(options) do
            if key ~= 'own' then api.Unknown('Wardrobe.GetPieces: an option', key, { 'own' }) end
        end
        own = api.Arg(where, 3, options.own, 'boolean?', 'options.own') or false
    end
    server(where)
    return P.wardrobePieces(model, category, own)
end)

Wardrobe:Function('GetOutfits', function(model)
    local where = 'Wardrobe.GetOutfits'
    model = api.Model(where, 1, model)
    server(where)
    return P.wardrobeOutfits(model)
end)

Wardrobe:Function('GetVariants', function(model, piece)
    local where = 'Wardrobe.GetVariants'
    model = api.Model(where, 1, model)
    piece = hash(where, 2, piece, 'piece')
    server(where)
    return P.wardrobeVariants(model, piece)
end)

Wardrobe:Function('GetCategory', function(piece)
    local where = 'Wardrobe.GetCategory'
    piece = hash(where, 1, piece, 'piece')
    server(where)
    return P.wardrobeCategory(piece)
end)
