-- SPDX-License-Identifier: LGPL-3.0-or-later
-- From XEL's xel_character, pieces.luau (github.com/xel-framework/xel, commit 2d36c50f), by Xeltax;
-- adapted for ROME VI, December 2026: Lua 5.4, hashes as integers, a fixed order of parts.
--
-- What a look is, for the screen: {part = hash}. `face` is the head; the other parts are those
-- of looks.lua. Nothing in a look is trusted before Pieces.checked has read it.

Pieces = {}

-- The tabs of the screen, and what each has.
Pieces.tabs = {
    { id = 'face', icon = 'face', focus = 'face', parts = { 'face' } },
    { id = 'skin', icon = 'skin', focus = 'face', parts = { 'skin' } },
    { id = 'hair', icon = 'hair', focus = 'face', parts = { 'hair', 'haircolor', 'brows', 'browscolor' } },
    { id = 'beard', icon = 'beard', focus = 'face', parts = { 'beard', 'beardcolor' } },
    { id = 'makeup', icon = 'makeup', focus = 'face', parts = { 'lips', 'liner', 'shadow', 'blush' }, only = 'f' },
    { id = 'body', icon = 'body', focus = 'body', parts = { 'weight', 'muscle', 'arms', 'hips', 'thighs' } },
    { id = 'tattoos', icon = 'tattoo', focus = 'body', short = true, parts = { 'tattooneck', 'tattooleft', 'tattooright', 'tattoochest', 'tattooback', 'tattoolegl', 'tattoolegr' } },
    { id = 'outfit', icon = 'outfit', focus = 'body', parts = { 'top', 'legs', 'shoes' } },
}
Pieces.kind = { skin = 'tones', haircolor = 'tones', browscolor = 'tones', beardcolor = 'tones', weight = 'steps', muscle = 'steps', arms = 'steps', hips = 'steps', thighs = 'steps' }

-- Parts that may be left out, and parts a whole, dressed person always has.
local OPTIONAL = { hair = true, beard = true, lips = true, liner = true, shadow = true, blush = true }
local NEEDED = { 'haircolor', 'brows', 'browscolor', 'top', 'legs', 'shoes' }
local SHAPE = { 'weight', 'muscle', 'arms', 'hips', 'thighs' }
-- The pieces a face row stands for, in the order the game is given them.
local FACE_PIECES = { 'head', 'eyes', 'teeth', 'caps', 'upper', 'lower' }
-- The most a 32-bit hash can be.
local MOST_HASH = 0xFFFFFFFF

-- Every part, in the order of the tabs: the order pieces are listed in.
Pieces.order = {}
for _, tab in ipairs(Pieces.tabs) do
    for _, part in ipairs(tab.parts) do
        if part ~= 'face' then
            table.insert(Pieces.order, part)
        end
    end
end

function Pieces.optional(part)
    return OPTIONAL[part] == true or part:sub(1, 6) == 'tattoo'
end

-- An option's hash: a number, or a tone's `hash`.
local function hashOf(option)
    if type(option) == 'table' then
        return option.hash
    end
    return option
end
Pieces.hash = hashOf

-- A hash as a script or the page sends it: an integer, or up to eight hex digits. nil when it
-- is neither.
function Pieces.read(value)
    if math.type(value) == 'integer' then
        if value >= 1 and value <= MOST_HASH then
            return value
        end
        return nil
    end
    if type(value) == 'string' and value:match('^%x%x?%x?%x?%x?%x?%x?%x?$') then
        local hash = tonumber(value, 16)
        if hash ~= 0 then
            return hash
        end
    end
    return nil
end

-- A hash as the page shows it.
function Pieces.text(hash)
    return ('%08x'):format(hash)
end

-- sex -> part -> hash -> true, and sex -> head -> its face row.
local known, heads = {}, {}
for sex, one in pairs(Looks) do
    known[sex], heads[sex] = {}, {}
    for _, face in ipairs(one.faces) do
        heads[sex][face.head] = face
    end
    for part, list in pairs(one.parts) do
        known[sex][part] = {}
        for _, option in ipairs(list) do
            known[sex][part][hashOf(option)] = true
        end
    end
end

function Pieces.model(sex)
    return Looks[sex].model
end

local function middle(list)
    if not list then
        return nil
    end
    return hashOf(list[math.ceil(#list / 2)])
end

-- Someone to begin with, dressed.
function Pieces.first(sex)
    local one = Looks[sex]
    local look = { face = one.faces[1].head, skin = one.faces[1].skin, hair = hashOf(one.parts.hair[1]) }
    for _, part in ipairs(NEEDED) do
        look[part] = one.parts[part] and hashOf(one.parts[part][1])
    end
    if one.parts.beardcolor then
        look.beardcolor = hashOf(one.parts.beardcolor[1])
    end
    for _, part in ipairs(SHAPE) do
        look[part] = middle(one.parts[part])
    end
    return look
end

-- The look with only what there is, and nothing that has to be there missing: whatever comes
-- in, a whole and dressed person comes out. `drop`: hashes nobody may choose.
function Pieces.checked(sex, look, drop)
    local out = Pieces.first(sex)
    if type(look) ~= 'table' then
        return out
    end
    local function ok(value)
        local hash = Pieces.read(value)
        if hash and not (drop and drop[hash]) then
            return hash
        end
        return nil
    end
    local face = ok(look.face)
    if face and heads[sex][face] then
        out.face = face
        out.skin = heads[sex][face].skin
    end
    for part, list in pairs(known[sex]) do
        local hash = ok(look[part])
        if hash and list[hash] then
            out[part] = hash
        elseif Pieces.optional(part) then
            out[part] = nil
        end
    end
    return out
end

-- Every piece the game makes them from, as integers: the face's pieces, what is always worn,
-- then each part in the order of the tabs.
function Pieces.list(sex, look)
    local one, face = Looks[sex], heads[sex][look.face]
    local out, have = {}, {}
    local function add(hash)
        if hash and not have[hash] then
            have[hash] = true
            table.insert(out, hash)
        end
    end
    for _, name in ipairs(FACE_PIECES) do
        add(face[name])
    end
    for _, hash in ipairs(one.under) do
        add(hash)
    end
    for _, hash in ipairs(one.lashes) do
        add(hash)
    end
    for _, part in ipairs(Pieces.order) do
        if not (part == 'beardcolor' and not look.beard) then
            add(look[part])
        end
    end
    return out
end

-- The look as the page has it: hashes as text.
function Pieces.forPage(look)
    local out = {}
    for part, hash in pairs(look) do
        out[part] = Pieces.text(hash)
    end
    return out
end

-- The body a look's model is: 'm', 'f', or nil.
function Pieces.bodyOf(model)
    for sex, one in pairs(Looks) do
        if one.model == model then
            return sex
        end
    end
    return nil
end
