-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Menu (3.33): a list of items shown in the game's own list menu, one player at a time. The
-- items, their data and every player's own changes stay here; the server sends a game only what
-- a row shows (`P.ui`, the server's `ui.rs`), and a choice comes back as the number of a row it
-- sent, which the server checks before Menu.OnSelected.
--
-- A menu is its resource's. Its private state is { id, title, style, currency, items, byId,
-- perPlayer }: `perPlayer[playerId]` the changes `menu:Open` was given for that player, kept
-- while it is open for them.
local api, P = ...
local type, mathtype, ipairs, pairs, next, sort, tostring = type, math.type, ipairs, pairs, next, table.sort, tostring

local Menu = api.Class('Menu', { var = 'menu' })
local mine = {}   -- id -> Menu, this resource's
local deleted = {} -- id -> Menu deleted, until its last OnClosed is heard

local MAX_TITLE, MAX_ROW, MAX_CATEGORY, MAX_CURRENCY = 60, 120, 60, 8
local MAX_ITEMS, MAX_CATEGORIES = 256, 32

-- How each style is shown: a function(menu, player, rows, highlight, at) that opens it, or
-- false for a style this server cannot show yet. A new style is one more entry.
local STYLES = { list = true, shop = false }

local function ui(where)
    local found = P.ui
    if not found then api.Fail('%s: menus need the server', where) end
    return found
end

local function text(where, what, value, most, required)
    if value == nil and not required then return nil end
    if type(value) ~= 'string' then
        api.Fail('%s: %s must be a string, not %s', where, what, api.ClassOf(value) or type(value))
    end
    if (required and #value < 1) or #value > most then
        api.Fail('%s: %s must be %s to %d bytes, not %d', where, what, required and 1 or 0, most, #value)
    end
    return value
end

local ITEM_KEYS = { id = true, label = true, description = true, price = true, category = true, disabled = true, data = true }
local CHANGE_KEYS = { label = true, description = true, price = true, disabled = true }

local function price(where, what, value)
    if value == nil then return nil end
    if mathtype(value) == 'float' and value == math.floor(value) then value = math.tointeger(value) end
    if mathtype(value) ~= 'integer' or value < 0 then
        api.Fail('%s: %s must be a whole number, 0 or more, not %s', where, what, tostring(value))
    end
    return value
end

-- A change to an item (SetItem, perPlayer): checked.
local function changes(where, what, value)
    if type(value) ~= 'table' or api.ClassOf(value) then
        api.Fail('%s: %s must be a table of changes, not %s', where, what, api.ClassOf(value) or type(value))
    end
    for key in pairs(value) do
        if not CHANGE_KEYS[key] then api.Unknown(what, key, { 'label', 'description', 'price', 'disabled' }) end
    end
    return {
        label = text(where, what .. '.label', value.label, MAX_ROW, false),
        description = text(where, what .. '.description', value.description, MAX_ROW, false),
        price = price(where, what .. '.price', value.price),
        disabled = api.Arg(where, 1, value.disabled, 'boolean?', 'disabled'),
    }
end

-- The items, checked and copied: the list and the items by id.
local function items(where, list)
    if type(list) ~= 'table' or api.ClassOf(list) then
        api.Fail('%s: items must be a list of tables, not %s', where, api.ClassOf(list) or type(list))
    end
    api.WholeList(where, 'items', list)
    if #list > MAX_ITEMS then api.Fail('%s: a menu has at most %d items, not %d', where, MAX_ITEMS, #list) end
    local out, byId, categories, count = {}, {}, {}, 0
    for i, item in ipairs(list) do
        local what = 'item ' .. i
        if type(item) ~= 'table' or api.ClassOf(item) then
            api.Fail('%s: %s must be a table, not %s', where, what, api.ClassOf(item) or type(item))
        end
        for key in pairs(item) do
            if not ITEM_KEYS[key] then
                api.Unknown('A menu item', key, { 'id', 'label', 'description', 'price', 'category', 'disabled', 'data' })
            end
        end
        local id = item.id
        if type(id) ~= 'string' and mathtype(id) ~= 'integer' then
            api.Fail('%s: %s needs an id, a string or an integer', where, what)
        end
        if byId[id] then api.Fail("%s: two items have the id %s", where, tostring(id)) end
        local copy = {
            id = id,
            label = text(where, what .. ' label', item.label, MAX_ROW, true),
            description = text(where, what .. ' description', item.description, MAX_ROW, false),
            price = price(where, what .. ' price', item.price),
            category = text(where, what .. ' category', item.category, MAX_CATEGORY, false),
            disabled = api.Arg(where, 1, item.disabled, 'boolean?', 'disabled') == true,
            data = item.data,
        }
        if copy.category and not categories[copy.category] then
            categories[copy.category] = true
            count = count + 1
            if count > MAX_CATEGORIES then
                api.Fail('%s: a menu has at most %d categories', where, MAX_CATEGORIES)
            end
        end
        out[i], byId[id] = copy, copy
    end
    return out, byId
end

-- An item as one player sees it: the menu's, with their changes.
local function seen(item, change)
    local copy = {}
    for key, value in pairs(item) do copy[key] = value end
    if change then
        for key, value in pairs(change) do copy[key] = value end
    end
    return copy
end

-- The rows sent to one player's game: never an id or data.
local function rows(state, playerId)
    local mineFor = state.perPlayer[playerId] or {}
    local out = {}
    for i, item in ipairs(state.items) do
        local shown = seen(item, mineFor[item.id])
        out[i] = {
            label = shown.label,
            description = shown.description,
            price = shown.price and (state.currency .. tostring(shown.price)) or nil,
            category = shown.category,
            disabled = shown.disabled or nil,
        }
    end
    return out
end

Menu:Function('Create', function(options)
    local where = 'Menu.Create'
    api.Arg(where, 1, options, 'table', 'options')
    for key in pairs(options) do
        if key ~= 'title' and key ~= 'style' and key ~= 'items' and key ~= 'currency' then
            api.Unknown('A menu option', key, { 'title', 'style', 'items', 'currency' })
        end
    end
    local style = options.style or 'list'
    if STYLES[style] == nil then
        api.Fail("%s: style must be 'list' or 'shop', not %s", where, tostring(style))
    end
    local list, byId = items(where, options.items or {})
    local state = {
        id = ui(where).menuId(),
        title = text(where, 'title', options.title, MAX_TITLE, false) or '',
        style = style,
        currency = text(where, 'currency', options.currency, MAX_CURRENCY, false) or '$',
        items = list,
        byId = byId,
        perPlayer = {},
    }
    local menu = Menu:New(state)
    mine[state.id] = menu
    return menu
end)

Menu:Function('Get', function(id)
    return mine[api.Arg('Menu.Get', 1, id, 'integer', 'id')]
end)

Menu:Function('All', function()
    local ids = {}
    for id in pairs(mine) do ids[#ids + 1] = id end
    sort(ids)
    local list = {}
    for i, id in ipairs(ids) do list[i] = mine[id] end
    return list
end)

Menu:Function('GetOpen', function(player)
    api.Arg('Menu.GetOpen', 1, player, 'Player', 'player')
    local owner, id = ui('Menu.GetOpen').menuOf(player.Id)
    if owner ~= P.name then return nil end
    return mine[id]
end)

Menu:Property('Id', function(self) return api.Data(self).id end)

Menu:Method('GetItems', function(self)
    local list = {}
    for i, item in ipairs(api.Data(self).items) do list[i] = seen(item) end
    return list
end)

-- Every player who has it open is sent its rows again.
local function refresh(self)
    local state = api.Data(self)
    if mine[state.id] ~= self then return end
    for _, playerId in ipairs(ui('Menu').menuPlayers(state.id)) do
        ui('Menu').menuRows(playerId, state.id, rows(state, playerId))
    end
end

Menu:Method('SetItems', function(self, list)
    local state = api.Data(self)
    state.items, state.byId = items('menu:SetItems', list)
    if #state.items == 0 then
        ui('menu:SetItems').menuClose(nil, state.id, 'script')
    else
        refresh(self)
    end
    return true
end)

Menu:Method('SetItem', function(self, id, change)
    local where = 'menu:SetItem'
    local state = api.Data(self)
    local item = state.byId[id]
    if item == nil then
        api.Fail('%s: the menu has no item %s', where, tostring(id))
    end
    for key, value in pairs(changes(where, 'argument 2 (changes)', change)) do item[key] = value end
    refresh(self)
    return true
end)

local function anchor(where, value)
    if value == nil then return nil end
    if api.Is(value, 'Interaction') then return { interaction = value.Id } end
    if api.Is(value, 'Player') then return { player = value.Id } end
    if api.Is(value, 'Vehicle') or api.Is(value, 'Ped') or api.Is(value, 'Object') then
        return { entity = api.Data(value).id }
    end
    local x, y, z = api.Position(where, 2, value, 'at')
    return { position = { x, y, z } }
end

Menu:Method('Open', function(self, player, options)
    local where = 'menu:Open'
    api.Arg(where, 1, player, 'Player', 'player')
    options = api.Arg(where, 2, options, 'table?', 'options') or {}
    for key in pairs(options) do
        if key ~= 'at' and key ~= 'highlight' and key ~= 'perPlayer' then
            api.Unknown('A menu:Open option', key, { 'at', 'highlight', 'perPlayer' })
        end
    end
    local state = api.Data(self)
    if mine[state.id] ~= self then return false, 'gone' end
    if #state.items == 0 then api.Fail('%s: the menu has no items', where) end
    local own = {}
    if options.perPlayer ~= nil then
        api.Arg(where, 2, options.perPlayer, 'table', 'perPlayer')
        for id, change in pairs(options.perPlayer) do
            if state.byId[id] == nil then api.Fail('%s: perPlayer names %s, which the menu does not have', where, tostring(id)) end
            own[id] = changes(where, 'perPlayer[' .. tostring(id) .. ']', change)
        end
    end
    local highlight = 0
    if options.highlight ~= nil then
        for i, item in ipairs(state.items) do
            if item.id == options.highlight then highlight = i - 1 end
        end
    end
    local at = anchor(where, options.at)
    if not STYLES[state.style] then return false, 'unsupported' end
    local previous = state.perPlayer[player.Id]
    state.perPlayer[player.Id] = own
    local serial, why = ui(where).menuOpen(player.Id, state.id, state.title, rows(state, player.Id), highlight, at)
    if not serial then
        state.perPlayer[player.Id] = previous
        return false, why
    end
    return true
end)

Menu:Method('Close', function(self, player)
    local where = 'menu:Close'
    api.Arg(where, 1, player, 'Player?', 'player')
    return ui(where).menuClose(player and player.Id, api.Data(self).id, 'script')
end)

Menu:Method('IsOpenFor', function(self, player)
    api.Arg('menu:IsOpenFor', 1, player, 'Player', 'player')
    local owner, id = ui('menu:IsOpenFor').menuOf(player.Id)
    return owner == P.name and id == api.Data(self).id
end)

Menu:Method('GetPlayers', function(self)
    local list = {}
    for _, playerId in ipairs(ui('menu:GetPlayers').menuPlayers(api.Data(self).id)) do
        local player = api.Player(playerId)
        if player then list[#list + 1] = player end
    end
    return list
end)

Menu:Method('Delete', function(self)
    local state = api.Data(self)
    if mine[state.id] ~= self then return false end
    mine[state.id] = nil
    if ui('menu:Delete').menuClose(nil, state.id, 'deleted') then deleted[state.id] = self end
    return true
end)

-- What a hook's handlers get for a row (1 the first): the item as that player was shown it.
local function selection(menu, playerId, row)
    local state = api.Data(menu)
    local item = state.items[row]
    if item == nil then return nil end
    return { item = seen(item, (state.perPlayer[playerId] or {})[item.id]), index = row }
end

local function chosen(id, player, row)
    local menu, who = mine[id], api.Player(player)
    if menu == nil or who == nil then return end
    local picked = selection(menu, player, row)
    if picked == nil then return end
    return menu, who, picked
end

Menu:Hook('OnSelected', { from = chosen })
Menu:Hook('OnHighlighted', { from = chosen })
Menu:Hook('OnClosed', { from = function(id, player, reason)
    local menu = mine[id] or deleted[id]
    if menu == nil then return end
    local state = api.Data(menu)
    state.perPlayer[player] = nil
    if deleted[id] and next(state.perPlayer) == nil then deleted[id] = nil end
    local who = api.Player(player)
    if who == nil then return end
    return menu, who, reason
end })

Menu:ToString(function(self) return 'Menu ' .. api.Data(self).id end)
