-- SPDX-License-Identifier: LGPL-3.0-or-later
-- From XEL's xel_character, pieces.luau (github.com/xel-framework/xel, commit 2d36c50f), by Xeltax;
-- adapted for ROME VI, December 2026: Lua 5.4, hashes as integers, a fixed order of parts, and
-- every style of the game on both bodies (EveryStyle, every_style/styles.lua).
--
-- What a look is, for the screen: {part = hash}. `face` is the head; the other parts are those
-- of looks.lua and of every_style/styles.lua. Nothing in a look is trusted before Pieces.checked
-- has read it.

Pieces = {}

-- The tabs of the screen, and what each has.
Pieces.tabs = {
    { id = 'face', icon = 'face', focus = 'face', parts = { 'face' } },
    { id = 'skin', icon = 'skin', focus = 'face', parts = { 'skin' } },
    { id = 'hair', icon = 'hair', focus = 'face', parts = { 'hair', 'haircolor', 'brows', 'browscolor' } },
    { id = 'beard', icon = 'beard', focus = 'face', parts = { 'beard', 'beardcolor' } },
    { id = 'makeup', icon = 'makeup', focus = 'face', parts = { 'lips', 'liner', 'shadow', 'blush' } },
    { id = 'body', icon = 'body', focus = 'body', parts = { 'weight', 'muscle', 'arms', 'hips', 'thighs' } },
    { id = 'tattoos', icon = 'tattoo', focus = 'body', short = true, parts = { 'tattoohead', 'tattooneck', 'tattooleft', 'tattooright', 'tattoohandl', 'tattoohandr', 'tattoochest', 'tattooback', 'tattooside', 'tattoolegl', 'tattoolegr', 'tattoomore' } },
    { id = 'details', icon = 'details', focus = 'face', short = true, random = false, parts = { 'piercings', 'grills', 'nails', 'toenails', 'extras' } },
    { id = 'outfit', icon = 'outfit', focus = 'body', parts = { 'top', 'legs', 'shoes' } },
}
-- Parts Random leaves as they are: a face tattoo or a tattoo of no named place is a choice to make.
Pieces.chosenOnly = { tattoohead = true, tattoomore = true }
Pieces.kind = { skin = 'tones', haircolor = 'tones', browscolor = 'tones', beardcolor = 'tones', weight = 'steps', muscle = 'steps', arms = 'steps', hips = 'steps', thighs = 'steps' }

-- Parts that may be left out, and parts a whole, dressed person always has.
local OPTIONAL = {
    hair = true, beard = true, lips = true, liner = true, shadow = true, blush = true,
    piercings = true, grills = true, nails = true, toenails = true, extras = true,
}
local NEEDED = { 'haircolor', 'brows', 'browscolor', 'top', 'legs', 'shoes' }
local SHAPE = { 'weight', 'muscle', 'arms', 'hips', 'thighs' }
-- The parts that take every style of the game, of either body (with Config.EveryStyle): the
-- face, the skin, the body's shape and the clothes stay each body's own.
local STYLES = {
    hair = true, haircolor = true, brows = true, browscolor = true, beard = true, beardcolor = true,
    lips = true, liner = true, shadow = true, blush = true,
    piercings = true, grills = true, nails = true, toenails = true, extras = true,
}
-- The bodies' names in EveryStyle's lists of the styles made for each.
local BODY_NAME = { m = 'male', f = 'female' }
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

-- Whether a part takes every style of the game.
function Pieces.styled(part)
    return STYLES[part] == true or part:sub(1, 6) == 'tattoo'
end

-- Whether the screen offers every style of the game: EveryStyle is there and Config does not
-- turn it off.
function Pieces.everyStyle()
    return EveryStyle ~= nil and not (Config ~= nil and Config.EveryStyle == false)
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

-- The other body.
local function otherOf(sex)
    return sex == 'm' and 'f' or 'm'
end
Pieces.other = otherOf

-- sex -> hash -> true: the styles made for each body; read the first time they are needed.
local made = nil
local function madeFor(sex, hash)
    if not made then
        made = {}
        for body, name in pairs(BODY_NAME) do
            made[body] = {}
            for _, style in ipairs(EveryStyle and EveryStyle[name] or {}) do
                made[body][style] = true
            end
        end
    end
    if made[sex][hash] then
        return 'own'
    elseif made[otherOf(sex)][hash] then
        return 'other'
    end
    return nil
end

-- Long work in pieces: a script may run only so long between two waits, and every style of a
-- body is many thousand options. Each list is made the first time it is asked for, and kept;
-- the server's catalogue asks for them one by one before anyone can choose, with `pause`, a
-- function that waits, called after every PAUSE_EVERY options.
Pieces.PAUSE_EVERY = 400
local cached = { [true] = { m = {}, f = {} }, [false] = { m = {}, f = {} } }

-- Every option of a part for body `sex`, in the order the screen lists them: the body's own list
-- (looks.lua), then, for a part that takes every style, the other body's list and the rest of
-- the game's styles (EveryStyle). Each {hash, own = its place in the body's own list, colour,
-- made = 'own' | 'other' | nil: the body the style was made for, family: a hair colour's
-- family}. `every`: with every style.
function Pieces.options(sex, part, every, pause)
    every = every == true
    local kept = cached[every][sex][part]
    if kept then
        return kept
    end
    local out, have, done = {}, {}, 0
    local function add(option, own, mine, family)
        done = done + 1
        if pause and done % Pieces.PAUSE_EVERY == 0 then
            pause()
        end
        local hash = hashOf(option)
        if have[hash] then
            return
        end
        have[hash] = true
        table.insert(out, {
            hash = hash,
            own = own,
            colour = type(option) == 'table' and option.colour or nil,
            made = mine or madeFor(sex, hash),
            family = family,
        })
    end
    for i, option in ipairs(Looks[sex].parts[part] or {}) do
        add(option, i, 'own', nil)
    end
    if every and EveryStyle and Pieces.styled(part) then
        for _, option in ipairs(Looks[otherOf(sex)].parts[part] or {}) do
            add(option, nil, 'other', nil)
        end
        local families = part == 'haircolor' and EveryStyle.haircolorFamilies or ''
        for i, hash in ipairs(EveryStyle.parts[part] or {}) do
            local family = families:sub(i, i)
            add(hash, nil, nil, family ~= ' ' and family ~= '' and family or nil)
        end
    end
    cached[every][sex][part] = out
    return out
end

-- sex -> part -> hash -> true; sex -> hash -> part; sex -> head -> its face row.
local known, partOf, heads = {}, {}, {}
for sex, one in pairs(Looks) do
    known[sex], partOf[sex], heads[sex] = {}, {}, {}
    for _, face in ipairs(one.faces) do
        heads[sex][face.head] = face
    end
end

-- The options of a part of body `sex` a look may have, as a set: made the first time.
function Pieces.learn(sex, part, pause)
    local set = known[sex][part]
    if set then
        return set
    end
    set = {}
    for i, option in ipairs(Pieces.options(sex, part, Pieces.everyStyle(), pause)) do
        if pause and i % Pieces.PAUSE_EVERY == 0 then
            pause()
        end
        set[option.hash] = true
        if not partOf[sex][option.hash] then
            partOf[sex][option.hash] = part
        end
    end
    known[sex][part] = set
    return set
end

-- The part of body `sex` a hash is an option of, or nil.
function Pieces.partOf(sex, hash)
    for _, part in ipairs(Pieces.order) do
        Pieces.learn(sex, part)
    end
    return partOf[sex][hash]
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
    for _, part in ipairs(Pieces.order) do
        local list = Pieces.learn(sex, part)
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
