-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Wardrobe (3.39): what a ped model can wear, by category, the other colours of its pieces, and
-- the game's outfits for it, from the server's own table. Everything returns at once. The server
-- registers the primitives (crates/romevi-server/src/resources/api/wardrobe.rs):
-- P.wardrobeCategories(model), P.wardrobePieces(model, category, ownOnly),
-- P.wardrobeOutfits(model), P.wardrobeCategory(piece) and P.wardrobeVariants(model, piece).
local api, P = ...
local type, tostring, mathtype, ipairs, pairs = type, tostring, math.type, ipairs, pairs

local Wardrobe = api.Group('Wardrobe')

-- A piece of a skin as its 32-bit hash, or nil.
local function pieceOf(piece)
    if type(piece) == 'string' and piece ~= '' then return P.hashOf(piece) end
    if mathtype(piece) == 'integer' then return piece & 0xFFFFFFFF end
    return nil
end

-- A skin's colours: a piece then its key, again and again, each of a piece of `list`.
local function coloursOf(where, index, variants, list)
    if variants == nil then return {} end
    if type(variants) ~= 'table' or api.ClassOf(variants) then
        api.Fail('%s: argument %d (skin) needs variants, a table from a piece to a colour key', where, index)
    end
    local listed = {}
    for _, piece in ipairs(list) do listed[piece] = true end
    local colours = {}
    for piece, key in pairs(variants) do
        local hash = pieceOf(piece)
        if hash == nil then
            api.Fail('%s: a piece of the skin\'s variants must be a name or a 32-bit hash', where)
        end
        if not listed[hash] then
            api.Fail('%s: variants has a colour for %s, which is not one of the skin\'s pieces', where, tostring(piece))
        end
        if mathtype(key) ~= 'integer' or key == 0 then
            api.Fail('%s: the colour of %s must be a 32-bit key, not 0', where, tostring(piece))
        end
        colours[#colours + 1] = hash
        colours[#colours + 1] = key & 0xFFFFFFFF
    end
    return colours
end

-- The heights a skin may give, in centimetres (romevi_session::LOOK_HEIGHTS, which checks again).
local SHORTEST, TALLEST, HEIGHT_STEP = 162, 192, 5

-- A skin's height; 0 for the model's own.
local function heightOf(where, index, height)
    if height == nil then return 0 end
    if mathtype(height) ~= 'integer' or height < SHORTEST or height > TALLEST
        or (height - SHORTEST) % HEIGHT_STEP ~= 0 then
        api.Fail('%s: argument %d (skin): height must be %d to %d centimetres in steps of %d, not %s',
            where, index, SHORTEST, TALLEST, HEIGHT_STEP, tostring(height))
    end
    return height
end

-- A skin argument: its model's key, its pieces' hashes, its colours and its height.
function api.Skin(where, index, look)
    api.Arg(where, index, look, 'table', 'skin')
    for key in pairs(look) do
        if key ~= 'model' and key ~= 'pieces' and key ~= 'variants' and key ~= 'height' then
            api.Unknown('A skin', key, { 'model', 'pieces', 'variants', 'height' })
        end
    end
    local model = api.Model(where, index, look.model)
    local pieces = look.pieces or {}
    if type(pieces) ~= 'table' or api.ClassOf(pieces) then
        api.Fail('%s: argument %d (skin) needs pieces, a list of hashes', where, index)
    end
    api.WholeList(where, 'pieces', pieces)
    local list = {}
    for i, piece in ipairs(pieces) do
        list[i] = pieceOf(piece)
        if list[i] == nil then
            api.Fail('%s: piece %d of the skin must be a name or a 32-bit hash', where, i)
        end
    end
    return model, list, coloursOf(where, index, look.variants, list), heightOf(where, index, look.height)
end

-- A skin as scripts read it, from its model's key, its pieces, its colours (a piece then its key,
-- again and again) and its height (0: the model's own, left out).
function api.SkinOf(model, pieces, colours, height)
    local skin = { model = model, pieces = pieces }
    if colours and #colours > 0 then
        skin.variants = {}
        for i = 1, #colours, 2 do skin.variants[colours[i]] = colours[i + 1] end
    end
    if height and height ~= 0 then skin.height = height end
    return skin
end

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
