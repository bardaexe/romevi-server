-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- `player.CharacterSwitcher` (3.50, PlayerCharacterSwitcher): the characters a player may switch
-- to, shown on the key the story uses for its own, and the hooks of `CharacterSwitcher`. The
-- entries alone decide: a player with none has no switcher. The server keeps them (`P.ui`, the
-- server's `switcher.rs`), each under its resource and the id the script gave it, and the game
-- reports a choice by a number of the server's.
--
-- An id is a string or an integer: it goes to the server as a string with a mark of which it was.
local api, P = ...
local type, mathtype, pairs, ipairs, tostring = type, math.type, pairs, ipairs, tostring

local CharacterSwitcher = api.Group('CharacterSwitcher')
local PlayerCharacterSwitcher = api.Class('PlayerCharacterSwitcher', { var = 'switcher' })

local MAX_ID, MAX_NAME, MAX_LINE = 64, 40, 60
local FIELDS = { 'id', 'name', 'line', 'skin', 'picture', 'locked', 'current' }
local CHANGES = { 'name', 'line', 'skin', 'picture', 'locked', 'current' }
local OPTIONS = { 'name', 'line', 'counter', 'slots' }
local MAX_SLOTS = 65535
local INTEGER, STRING = 'i', 's'

local switchers = setmetatable({}, { __mode = 'k' })    -- Player -> PlayerCharacterSwitcher

local function ui(where)
    local found = P.ui
    if not found then api.Fail('%s: the character switcher needs the server', where) end
    return found
end

local function playerId(self) return api.Data(self).player.Id end

local function wireId(where, id)
    if mathtype(id) == 'integer' then return INTEGER .. id end
    if type(id) ~= 'string' or #id < 1 or #id > MAX_ID then
        api.Fail('%s: a character needs an id: an integer, or a string of 1 to %d bytes', where, MAX_ID)
    end
    return STRING .. id
end

local function scriptId(id)
    local value = id:sub(2)
    if id:sub(1, 1) == INTEGER then return math.tointeger(tonumber(value)) end
    return value
end

local function text(where, what, value, least, most)
    if type(value) ~= 'string' or #value < least or #value > most then
        api.Fail('%s: %s must be a string of %d to %d bytes', where, what, least, most)
    end
    return value
end

local function known(where, what, value, names, whose)
    if type(value) ~= 'table' or api.ClassOf(value) then
        api.Fail('%s: %s must be a table, not %s', where, what, api.ClassOf(value) or type(value))
    end
    for key in pairs(value) do
        local found = false
        for _, name in ipairs(names) do found = found or name == key end
        if not found then api.Unknown(whose or 'A character', key, names) end
    end
end

-- What `given` (the call's argument of that number) says of a character, checked, over what it was
-- (`before`). False takes the line, the skin, the picture or the lock off. The picture comes back
-- beside it: its bytes, '' for none any more, or nil for no change.
local function character(where, argument, given, before)
    local out = { name = before.name, line = before.line, skin = before.skin, locked = before.locked }
    if given.name ~= nil or not before.name then
        out.name = text(where, 'name', given.name, 1, MAX_NAME)
    end
    if given.line ~= nil then
        out.line = given.line and text(where, 'line', given.line, 0, MAX_LINE) or nil
    end
    if given.skin ~= nil then
        out.skin = given.skin and { api.Skin(where, argument, given.skin) } or nil
    end
    if given.locked == true then
        out.locked = ''
    elseif given.locked ~= nil then
        out.locked = given.locked and text(where, 'locked', given.locked, 0, MAX_LINE) or nil
    end
    local picture = given.picture
    if picture == false then
        picture = ''
    elseif picture ~= nil and (type(picture) ~= 'string' or picture == '') then
        api.Fail('%s: picture must be the bytes of a PNG file', where)
    end
    api.Arg(where, argument, given.current, 'boolean?', 'current')
    return out, picture
end

local function done(ok, why)
    if ok then return true end
    return false, why
end

api.Extend('Player'):Property('CharacterSwitcher', function(player)
    local found = switchers[player]
    if not found then
        found = PlayerCharacterSwitcher:New({ player = player })
        switchers[player] = found
    end
    return found
end)

PlayerCharacterSwitcher:Property('Player', function(self) return api.Data(self).player end)

PlayerCharacterSwitcher:Method('Add', function(self, options)
    local where = 'switcher:Add'
    local owner = playerId(self)
    known(where, 'argument 1 (character)', options, FIELDS)
    local id = wireId(where, options.id)
    local entry, picture = character(where, 1, options, {})
    if picture == '' then picture = nil end
    if not api.Data(self).player:IsConnected() then return false, 'gone' end
    local ok, why = ui(where).switcherAdd(owner, id, entry, picture)
    if not ok then return false, why end
    if options.current then ui(where).switcherCurrent(owner, id) end
    return true
end)

-- This resource's entry under `id`, as the server hands it over, or nil.
local function entryOf(where, owner, id)
    for _, entry in ipairs(ui(where).switcherEntries(owner)) do
        if entry.id == id then return entry end
    end
end

PlayerCharacterSwitcher:Method('Change', function(self, id, changes)
    local where = 'switcher:Change'
    local owner = playerId(self)
    id = wireId(where, id)
    known(where, 'argument 2 (changes)', changes, CHANGES)
    local before = entryOf(where, owner, id)
    if not before then return false, 'gone' end
    local entry, picture = character(where, 2, changes, before)
    local ok, why = ui(where).switcherChange(owner, id, entry, picture)
    if not ok then return false, why end
    if changes.current then
        ui(where).switcherCurrent(owner, id)
    elseif changes.current == false and before.current then
        ui(where).switcherCurrent(owner, nil)
    end
    return true
end)

PlayerCharacterSwitcher:Method('Remove', function(self, id)
    local where = 'switcher:Remove'
    return ui(where).switcherRemove(playerId(self), wireId(where, id))
end)

PlayerCharacterSwitcher:Method('Clear', function(self)
    local where = 'switcher:Clear'
    return ui(where).switcherRemove(playerId(self), nil)
end)

PlayerCharacterSwitcher:Method('SetCurrent', function(self, id)
    local where = 'switcher:SetCurrent'
    local owner = playerId(self)
    if id ~= nil then id = wireId(where, id) end
    return done(ui(where).switcherCurrent(owner, id))
end)

local function shown(entry)
    local skin = entry.skin
    return {
        id = scriptId(entry.id),
        name = entry.name,
        line = entry.line ~= '' and entry.line or nil,
        skin = skin and api.SkinOf(skin[1], skin[2], skin[3], skin[4]) or nil,
        locked = entry.locked,
        current = entry.current,
    }
end

PlayerCharacterSwitcher:Method('GetCurrent', function(self)
    local where = 'switcher:GetCurrent'
    for _, entry in ipairs(ui(where).switcherEntries(playerId(self))) do
        if entry.current then return scriptId(entry.id) end
    end
    return nil
end)

PlayerCharacterSwitcher:Method('Get', function(self, id)
    local where = 'switcher:Get'
    local owner = playerId(self)
    local entry = entryOf(where, owner, wireId(where, id))
    return entry and shown(entry) or nil
end)

PlayerCharacterSwitcher:Method('All', function(self)
    local where = 'switcher:All'
    local list = {}
    for i, entry in ipairs(ui(where).switcherEntries(playerId(self))) do
        list[i] = shown(entry)
    end
    return list
end)

-- What is given, over what there is. False for the slots: as many as there is room for.
PlayerCharacterSwitcher:Method('SetOptions', function(self, options)
    local where = 'switcher:SetOptions'
    local owner = playerId(self)
    known(where, 'argument 1 (options)', options, OPTIONS, 'The switcher')
    local now = ui(where).switcherOptions(owner)
    for _, name in ipairs({ 'name', 'line', 'counter' }) do
        api.Arg(where, 1, options[name], 'boolean?', name)
        if options[name] ~= nil then now[name] = options[name] end
    end
    local slots = options.slots
    if slots == false then
        now.slots = nil
    elseif slots ~= nil then
        if mathtype(slots) ~= 'integer' or slots < 1 or slots > MAX_SLOTS then
            api.Fail('%s: slots must be a whole number of 1 to %d, or false', where, MAX_SLOTS)
        end
        now.slots = slots
    end
    if not api.Data(self).player:IsConnected() then return false, 'gone' end
    ui(where).switcherSetOptions(owner, now)
    return true
end)

PlayerCharacterSwitcher:Method('GetOptions', function(self)
    return ui('switcher:GetOptions').switcherOptions(playerId(self))
end)

PlayerCharacterSwitcher:Method('Select', function(self, id)
    local where = 'switcher:Select'
    return done(ui(where).switcherSelect(playerId(self), wireId(where, id)))
end)

PlayerCharacterSwitcher:Method('Open', function(self)
    local where = 'switcher:Open'
    local owner = playerId(self)
    if not api.Data(self).player:IsConnected() then return false, 'gone' end
    return done(ui(where).switcherOpen(owner))
end)

PlayerCharacterSwitcher:Method('Close', function(self)
    local where = 'switcher:Close'
    return ui(where).switcherClose(playerId(self))
end)

PlayerCharacterSwitcher:Method('IsOpen', function(self)
    local where = 'switcher:IsOpen'
    local open = ui(where).switcherState(playerId(self))
    return open
end)

PlayerCharacterSwitcher:Method('IsSupported', function(self)
    local where = 'switcher:IsSupported'
    local _, supported = ui(where).switcherState(playerId(self))
    return supported
end)

-- Hooks: a choice is told to the resource whose character it is, by the server's word (`owner`).
CharacterSwitcher:Hook('OnChosen', { from = function(id, character, owner)
    if owner ~= P.name then return nil end
    local player = api.Player(id)
    if player then return player, scriptId(character) end
end })

CharacterSwitcher:Hook('OnClosed', { from = function(id, reason)
    local player = api.Player(id)
    if player then return player, reason end
end })
