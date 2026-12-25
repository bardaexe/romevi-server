-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

-- ScreenText inside an in-game function: the resource's texts on this player's screen, in the
-- game's own fonts, kept by name until taken away, the resource stops or the player leaves the
-- server. Runs after ingame/api.lua.
--
-- The game's primitive (ingame/game/install.rs): screenText(call, ...) -> answer, or nil and why
-- not. The framework keeps the texts and draws them every frame (romevi-client's
-- ingame/screen_text), and checks everything again.
local api, P = ...
local pairs, ipairs, type, mathtype, tostring = pairs, ipairs, type, math.type, tostring
local utf8len = utf8.len

local ScreenText = api.Group('ScreenText')

-- The game's text calls (romevi-client: ingame/screen_text/calls.rs).
local SET, REMOVE, REMOVE_ALL, WIDTH = 1, 2, 3, 4
-- Bounds; the game checks them again (romevi-game: ui/screen_text/texts.rs and layout.rs).
local MAX_NAME, MAX_CHARACTERS = 64, 512
local MIN_SIZE, MAX_SIZE = 4, 256
local MAX_COLOUR = 255
local FONTS = { 'regular', 'bold', 'condensed', 'heavy', 'mono', 'round', 'title', 'script' }
local ALIGNS = { 'left', 'centre', 'right' }
local KNOWN = { 'x', 'y', 'size', 'font', 'colour', 'align', 'wrap', 'outline', 'shadow' }

local function listed(list, value)
    for _, entry in ipairs(list) do
        if entry == value then return true end
    end
    return false
end

-- A number of an option from `low` to `high`.
local function between(where, index, given, name, low, high)
    local value = api.Arg(where, index, given[name], 'number?', name)
    if value ~= nil and (value ~= value or value < low or value > high) then
        api.Fail('%s: options.%s must be from %s to %s, not %s', where, name, tostring(low),
            tostring(high), tostring(value))
    end
    return value
end

-- A word of an option out of `words`.
local function word(where, index, given, name, words)
    local value = api.Arg(where, index, given[name], 'string?', name)
    if value ~= nil and not listed(words, value) then
        api.Fail("%s: options.%s must be one of '%s', not '%s'", where, name,
            table.concat(words, "', '"), value)
    end
    return value
end

-- `{ r, g, b, a? }`, each a whole number from 0 to 255.
local function colour(where, given)
    if given == nil then return nil end
    local fine = type(given) == 'table' and (#given == 3 or #given == 4)
    for key, value in pairs(type(given) == 'table' and given or {}) do
        local part = mathtype(key) == 'integer' and key >= 1 and key <= 4
        if not part or mathtype(value) ~= 'integer' or value < 0 or value > MAX_COLOUR then
            fine = false
        end
    end
    if not fine then
        api.Fail('%s: options.colour must be { r, g, b } or { r, g, b, a }, each a whole number from 0 to %d',
            where, MAX_COLOUR)
    end
    return { given[1], given[2], given[3], given[4] }
end

-- The options checked, as the game takes them; nil when none were given.
local function options(where, index, given)
    given = api.Arg(where, index, given, 'table?', 'options')
    if given == nil then return nil end
    for key in pairs(given) do
        if not listed(KNOWN, key) then api.Unknown('A ' .. where .. ' option', key, KNOWN) end
    end
    return {
        x = between(where, index, given, 'x', 0, 1),
        y = between(where, index, given, 'y', 0, 1),
        size = between(where, index, given, 'size', MIN_SIZE, MAX_SIZE),
        wrap = between(where, index, given, 'wrap', 0, 1),
        font = word(where, index, given, 'font', FONTS),
        align = word(where, index, given, 'align', ALIGNS),
        colour = colour(where, given.colour),
        outline = api.Arg(where, index, given.outline, 'boolean?', 'outline'),
        shadow = api.Arg(where, index, given.shadow, 'boolean?', 'shadow'),
    }
end

-- The words of a text: 1 to 512 characters of UTF-8.
local function words(where, index, text)
    text = api.Arg(where, index, text, 'string', 'text')
    local length = utf8len(text)
    if length == nil then api.Fail('%s: argument %d (text) must be UTF-8', where, index) end
    if length < 1 or length > MAX_CHARACTERS then
        api.Fail('%s: argument %d (text) must be 1 to %d characters, not %d', where, index,
            MAX_CHARACTERS, length)
    end
    return text
end

local function named(where, name)
    name = api.Arg(where, 1, name, 'string', 'name')
    if #name < 1 or #name > MAX_NAME then
        api.Fail('%s: argument 1 (name) must be 1 to %d bytes, not %d', where, MAX_NAME, #name)
    end
    return name
end

-- The game's answer; a refusal raises with its reason.
local function ask(where, call, ...)
    local answer, why = P.screenText(call, ...)
    if why ~= nil then api.Fail('%s: %s', where, why) end
    return answer
end

ScreenText:Function('Set', function(name, text, given)
    local where = 'ScreenText.Set'
    name = named(where, name)
    text = words(where, 2, text)
    if ask(where, SET, name, text, options(where, 3, given)) ~= true then
        return false, 'unsupported'
    end
    return true
end)

ScreenText:Function('Remove', function(name)
    return ask('ScreenText.Remove', REMOVE, named('ScreenText.Remove', name)) == true
end)

ScreenText:Function('RemoveAll', function()
    return ask('ScreenText.RemoveAll', REMOVE_ALL) == true
end)

ScreenText:Function('GetWidth', function(text, given)
    local where = 'ScreenText.GetWidth'
    text = words(where, 1, text)
    return ask(where, WIDTH, text, options(where, 2, given))
end)
