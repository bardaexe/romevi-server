-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- PauseEntry (3.44): an entry of a resource in the game's own pause (Esc) menu, which opens its
-- pages (PausePage). The server keeps it and decides who sees it (`P.ui`); where it is shown is
-- the player's game to say.
--
-- An entry is its resource's. Its private state is { id, label, pages, enabled, visibleTo,
-- inSettings }, `pages` the PausePage objects and `visibleTo` the players' ids.
local api, P = ...
local type, ipairs, pairs, sort, tostring = type, ipairs, pairs, table.sort, tostring

local PauseEntry = api.Class('PauseEntry', { var = 'entry' })
local mine = {} -- id -> PauseEntry, this resource's

local MAX_LABEL, MAX_PAGES = 40, 6
local OPTIONS = { 'label', 'pages', 'enabled', 'visibleTo', 'inSettings' }

local function ui(where)
    local found = P.ui
    if not found then api.Fail('%s: the pause menu needs the server', where) end
    return found
end

local function label(where, value)
    api.Arg(where, 1, value, 'string', 'label')
    if #value < 1 or #value > MAX_LABEL then
        api.Fail('%s: argument 1 (label) must be 1 to %d bytes, not %d', where, MAX_LABEL, #value)
    end
    return value
end

local function pages(where, value)
    if type(value) ~= 'table' or api.ClassOf(value) then
        api.Fail('%s: argument 1 (pages) must be a list of pages, not %s', where, api.ClassOf(value) or type(value))
    end
    api.WholeList(where, 'pages', value)
    if #value < 1 or #value > MAX_PAGES then
        api.Fail('%s: an entry has 1 to %d pages, not %d', where, MAX_PAGES, #value)
    end
    local list, seen = {}, {}
    for i, page in ipairs(value) do
        list[i] = api.Arg(where, 1, page, 'PausePage', 'pages')
        if seen[page] then api.Fail('%s: argument 1 (pages) has %s twice', where, tostring(page)) end
        seen[page] = true
    end
    return list
end

-- A player, a list of players, or nil: the ids.
local function players(where, value)
    if value == nil then return nil end
    if api.Is(value, 'Player') then return { value.Id } end
    if type(value) ~= 'table' or api.ClassOf(value) then
        api.Fail('%s: argument 1 (players) must be a Player or a list of players, not %s', where,
            api.ClassOf(value) or type(value))
    end
    local ids = {}
    api.WholeList(where, 'players', value)
    for i, player in ipairs(value) do ids[i] = api.Arg(where, 1, player, 'Player', 'players').Id end
    return ids
end

local function wire(state)
    local ids = {}
    for i, page in ipairs(state.pages) do ids[i] = page.Id end
    return {
        label = state.label, pages = ids, enabled = state.enabled, visibleTo = state.visibleTo,
        inSettings = state.inSettings,
    }
end

PauseEntry:Function('Create', function(options)
    local where = 'PauseEntry.Create'
    api.Arg(where, 1, options, 'table', 'options')
    for key in pairs(options) do
        local known = false
        for _, name in ipairs(OPTIONS) do known = known or name == key end
        if not known then api.Unknown('A pause entry option', key, OPTIONS) end
    end
    local state = {
        label = label(where, options.label),
        pages = pages(where, options.pages),
        enabled = api.Arg(where, 1, options.enabled, 'boolean?', 'enabled') ~= false,
        visibleTo = players(where, options.visibleTo),
        inSettings = api.Arg(where, 1, options.inSettings, 'boolean?', 'inSettings') == true,
    }
    local id, why = ui(where).pauseEntryCreate(wire(state))
    if not id then return false, why end
    state.id = id
    local entry = PauseEntry:New(state)
    mine[id] = entry
    return entry
end)

PauseEntry:Function('Get', function(id)
    return mine[api.Arg('PauseEntry.Get', 1, id, 'integer', 'id')]
end)

PauseEntry:Function('All', function()
    local ids = {}
    for id in pairs(mine) do ids[#ids + 1] = id end
    sort(ids)
    local list = {}
    for i, id in ipairs(ids) do list[i] = mine[id] end
    return list
end)

PauseEntry:Property('Id', function(self) return api.Data(self).id end)

-- Change one option; false and why when the server does not take it.
local function change(self, where, key, value)
    local state = api.Data(self)
    if mine[state.id] ~= self then return false, 'gone' end
    local before = state[key]
    state[key] = value
    local ok, why = ui(where).pauseEntrySet(state.id, wire(state))
    if ok then return true end
    state[key] = before
    return false, why
end

PauseEntry:Method('GetLabel', function(self) return api.Data(self).label end)
PauseEntry:Method('SetLabel', function(self, value)
    return change(self, 'entry:SetLabel', 'label', label('entry:SetLabel', value))
end)

PauseEntry:Method('GetPages', function(self)
    local list = {}
    for i, page in ipairs(api.Data(self).pages) do list[i] = page end
    return list
end)
PauseEntry:Method('SetPages', function(self, value)
    return change(self, 'entry:SetPages', 'pages', pages('entry:SetPages', value))
end)

PauseEntry:Method('IsEnabled', function(self) return api.Data(self).enabled end)
PauseEntry:Method('SetEnabled', function(self, enabled)
    local where = 'entry:SetEnabled'
    return change(self, where, 'enabled', api.Arg(where, 1, enabled, 'boolean', 'enabled'))
end)

PauseEntry:Method('SetEnabledFor', function(self, player, enabled)
    local where = 'entry:SetEnabledFor'
    api.Arg(where, 1, player, 'Player', 'player')
    enabled = api.Arg(where, 2, enabled, 'boolean?', 'enabled')
    local state = api.Data(self)
    if mine[state.id] ~= self then return false, 'gone' end
    if ui(where).pauseEntryEnableFor(state.id, player.Id, enabled) then return true end
    return false, 'gone'
end)

PauseEntry:Method('GetVisibleTo', function(self)
    local ids = api.Data(self).visibleTo
    if ids == nil then return nil end
    local list = {}
    for _, id in ipairs(ids) do
        local player = api.Player(id)
        if player then list[#list + 1] = player end
    end
    return list
end)
PauseEntry:Method('SetVisibleTo', function(self, list)
    return change(self, 'entry:SetVisibleTo', 'visibleTo', players('entry:SetVisibleTo', list))
end)

PauseEntry:Method('GetPlacement', function(self, player)
    local where = 'entry:GetPlacement'
    api.Arg(where, 1, player, 'Player', 'player')
    local state = api.Data(self)
    if mine[state.id] ~= self then return nil, 'gone' end
    return ui(where).pauseEntryPlacement(state.id, player.Id)
end)

PauseEntry:Method('Delete', function(self)
    local state = api.Data(self)
    if mine[state.id] ~= self then return false end
    mine[state.id] = nil
    return ui('entry:Delete').pauseEntryDelete(state.id)
end)

PauseEntry:ToString(function(self) return 'PauseEntry ' .. api.Data(self).id end)
