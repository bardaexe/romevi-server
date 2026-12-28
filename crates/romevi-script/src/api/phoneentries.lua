-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- What a resource puts in a phone's apps (3.51): entries, in the stock apps the server can stand
-- in for (PhoneStockApp, `phone:GetStockApp`) and in list apps of its own (PhoneApp), with the
-- same functions for both; and an own app opened, closed, told something and given the keyboard.
--
-- The server keeps what the player sees of an entry and gives it a number (`token`); its `id`,
-- its `data` and its functions stay here: `entries[token]` is { token, app, player, view }, where
-- view is the table scripts get. The server asks what the player may see when an app opens
-- (`romevi:phoneAsk`) and says what they chose (`romevi:phoneRun`), before the hooks.
local api, P = ...
local type, ipairs, pairs, tostring, mathtype, tointeger = type, ipairs, pairs, tostring, math.type,
    math.tointeger
local insert, remove = table.insert, table.remove

local Phone = api.Extend('Phone')
local PlayerPhone = api.Extend('PlayerPhone')
local PhoneApp = api.Extend('PhoneApp')
local PhoneStockApp = api.Class('PhoneStockApp', { var = 'app' })

local phone, text, only = api.PhoneP, api.PhoneText, api.PhoneOnly
local MAX_ID, MAX_TEXT, MAX_LONG, MAX_NOTE, MAX_TITLE, MAX_PATH = 64, 120, 1000, 32, 32, 256
local MAX_OPTIONS, MAX_MESSAGES, MAX_TAB, MAX_ORDER = 12, 50, 5, 1000
local ASK, RUN = 'romevi:phoneAsk', 'romevi:phoneRun'
local CONTACTS = 'contacts'

local entries = {}  -- token -> entry, this resource's

local function done(ok, why)
    if ok then return true end
    return false, why
end

-- How the server names an app: a stock app's word, or an own app's number.
local function target(app)
    local state = api.Data(app)
    return state.word or state.id
end

-- Checks ------------------------------------------------------------------------------------

local function entryId(where, value)
    if mathtype(value) == 'integer' then return value end
    if type(value) ~= 'string' then
        api.Fail('%s: id must be a string or a whole number, not %s', where, api.ClassOf(value) or type(value))
    end
    return text(where, 'id', value, MAX_ID, true)
end

local function plain(where, what, value)
    if type(value) ~= 'table' or api.ClassOf(value) then
        api.Fail('%s: %s must be a table, not %s', where, what, api.ClassOf(value) or type(value))
    end
    return value
end

local function flag(where, what, value)
    if value ~= nil and type(value) ~= 'boolean' then
        api.Fail('%s: %s must be true or false, not %s', where, what, api.ClassOf(value) or type(value))
    end
    return value
end

local function callback(where, what, value)
    if value ~= nil and type(value) ~= 'function' then
        api.Fail('%s: %s must be a function, not %s', where, what, api.ClassOf(value) or type(value))
    end
    return value
end

local function whole(where, what, value, least, most)
    if value ~= nil and (mathtype(value) ~= 'integer' or value < least or value > most) then
        api.Fail('%s: %s must be a whole number from %d to %d', where, what, least, most)
    end
    return value
end

local OPTION_FIELDS = {
    id = true, label = true, description = true, enabled = true, canInteract = true, action = true, data = true,
}

local function options(where, value)
    if type(value) ~= 'table' or api.ClassOf(value) then api.Fail('%s: options must be a list of tables', where) end
    api.WholeList(where, 'options', value)
    if #value > MAX_OPTIONS then
        api.Fail('%s: an entry has at most %d options, not %d', where, MAX_OPTIONS, #value)
    end
    local out, known = {}, {}
    for i, option in ipairs(value) do
        local what = 'option ' .. i
        plain(where, what, option)
        only('An option', option, OPTION_FIELDS)
        local id = option.id == nil and 'option' .. i or entryId(where .. ': ' .. what, option.id)
        if known[id] then api.Fail("%s: two options have the id '%s'", where, tostring(id)) end
        known[id] = true
        out[i] = {
            id = id,
            label = text(where, what .. '.label', option.label, MAX_TEXT, true),
            description = text(where, what .. '.description', option.description, MAX_TEXT, false) or '',
            enabled = flag(where, what .. '.enabled', option.enabled) ~= false,
            canInteract = callback(where, what .. '.canInteract', option.canInteract),
            action = callback(where, what .. '.action', option.action),
            data = option.data == nil and {} or plain(where, what .. '.data', option.data),
        }
    end
    return out
end

local function message(where, what, value)
    if type(value) == 'string' then value = { text = value } end
    plain(where, what, value)
    only('A message', value, { text = true, mine = true, time = true })
    return {
        text = text(where, what .. '.text', value.text, MAX_LONG, true),
        mine = flag(where, what .. '.mine', value.mine) or false,
        time = text(where, what .. '.time', value.time, MAX_NOTE, false) or '',
    }
end

local function messages(where, value)
    if type(value) ~= 'table' or api.ClassOf(value) then api.Fail('%s: messages must be a list', where) end
    api.WholeList(where, 'messages', value)
    if #value > MAX_MESSAGES then
        api.Fail('%s: an entry keeps at most %d messages, not %d', where, MAX_MESSAGES, #value)
    end
    local out = {}
    for i, one in ipairs(value) do out[i] = message(where, 'message ' .. i, one) end
    return out
end

-- How each field of an entry is checked: (where, value) -> the value kept.
local function words(name, most, required)
    return function(where, value) return text(where, name, value, most, required) end
end
local function yes(name) return function(where, value) return flag(where, name, value) end end
local function runs(name) return function(where, value) return callback(where, name, value) end end

local FIELDS = {
    label = words('label', MAX_TEXT, true),
    text = words('text', MAX_LONG, false),
    note = words('note', MAX_NOTE, false),
    body = words('body', MAX_LONG, false),
    number = words('number', MAX_NOTE, false),
    button = words('button', MAX_NOTE, false),
    picture = words('picture', MAX_PATH, true),
    unread = yes('unread'),
    enabled = yes('enabled'),
    canWrite = yes('canWrite'),
    canDelete = yes('canDelete'),
    tab = function(where, value) return whole(where, 'tab', value, 1, MAX_TAB) end,
    order = function(where, value) return whole(where, 'order', value, -MAX_ORDER, MAX_ORDER) end,
    options = options,
    messages = messages,
    data = function(where, value) return plain(where, 'data', value) end,
    canInteract = runs('canInteract'),
    action = runs('action'),
    onButton = runs('onButton'),
    onCall = runs('onCall'),
    onMessage = runs('onMessage'),
    onWritten = runs('onWritten'),
    onDelete = runs('onDelete'),
}
-- Where false is a value, not a field taken away.
local SWITCHES = { unread = true, enabled = true, canWrite = true, canDelete = true }
local ENTRY_FIELDS = { id = true }
for name in pairs(FIELDS) do ENTRY_FIELDS[name] = true end

-- `values` checked, then put in `view`; false takes a field away. A bad one changes nothing.
local function take(where, view, values)
    local checked = {}
    for name, value in pairs(values) do
        if name ~= 'id' and value ~= false then checked[name] = FIELDS[name](where, value) end
    end
    for name, value in pairs(values) do
        if name ~= 'id' then
            view[name] = checked[name]
            if value == false and SWITCHES[name] then view[name] = false end
        end
    end
end

-- An entry as the server takes it -----------------------------------------------------------

-- The options the player is offered: the script's, or in Contacts a call and a message.
local function offered(entry)
    local view = entry.view
    if view.options or api.Data(entry.app).word ~= CONTACTS then return view.options or {} end
    if not entry.usual then
        entry.usual = {
            { id = 'call', label = 'Call', description = '', enabled = true, data = {} },
            { id = 'message', label = 'Message', description = '', enabled = true, data = {} },
        }
    end
    entry.usual[1].action, entry.usual[2].action = view.onCall, view.onMessage
    return entry.usual
end

local function wire(where, entry)
    local view, chosen, said = entry.view, {}, {}
    for i, option in ipairs(offered(entry)) do
        chosen[i] = {
            label = option.label, text = option.description, disabled = not option.enabled,
            asks = option.canInteract ~= nil, call = option.id == 'call',
        }
    end
    for i, one in ipairs(view.messages or {}) do
        said[i] = { mine = one.mine, text = one.text, note = one.time }
    end
    local picture = view.picture
    local file = picture ~= nil and picture:find('/', 1, true) ~= nil
    if picture and not file then api.PhonePictureName(where, 'picture', picture) end
    return {
        label = view.label, text = view.text or view.number or '', note = view.note or '',
        body = view.body or '', picture = picture, file = file, button = view.button or '',
        dot = view.unread or false, disabled = view.enabled == false, asks = view.canInteract ~= nil,
        write = view.canWrite or false, delete = view.canDelete or false, tab = view.tab or 0,
        order = view.order or 0, options = chosen, messages = said,
    }
end

local function asks(entry)
    if entry.view.canInteract then return true end
    for _, option in ipairs(offered(entry)) do
        if option.canInteract then return true end
    end
    return false
end

-- What the player may see and do -------------------------------------------------------------

-- Only true is a yes; one that fails is a no, and says so in the console.
local function allowed(fn, entry, option)
    if fn == nil then return true end
    local who = api.Player(entry.player)
    if who == nil then return false end
    local ok, answer = pcall(fn, who, entry.app, entry.view, option)
    if not ok then
        print(("phone entry '%s': canInteract failed: %s"):format(tostring(entry.view.id), tostring(answer)))
        return false
    end
    return answer == true
end

local function answer(playerId, app)
    for token, entry in pairs(entries) do
        if entry.player == playerId and target(entry.app) == app and asks(entry) then
            local list = {}
            for i, option in ipairs(offered(entry)) do list[i] = allowed(option.canInteract, entry, option) end
            phone('canInteract').allowEntry(token, allowed(entry.view.canInteract, entry), list)
        end
    end
end

-- Which function of the entry each thing the player did runs.
local RUNS = { button = 'onButton', written = 'onWritten', delete = 'onDelete' }

local function run(_, _, token, option, written, what)
    local entry = entries[tointeger(token) or 0]
    if entry == nil or not allowed(entry.view.canInteract, entry) then return end
    local view, who = entry.view, api.Player(entry.player)
    if who == nil then return end
    if what == 'picked' then view.unread = false end
    if what == 'option' then
        local chosen = offered(entry)[tointeger(option)]
        if chosen and chosen.action and allowed(chosen.canInteract, entry, chosen) then
            chosen.action(who, entry.app, view, chosen)
        end
    elseif what == 'picked' then
        if view.action then view.action(who, entry.app, view) end
    elseif view[RUNS[what]] then
        view[RUNS[what]](who, entry.app, view, what == 'written' and written or nil)
    end
end

local function forget(entry)
    entries[entry.token] = nil
    local list = api.Data(entry.app).entries
    for place, one in ipairs(list) do
        if one == entry then
            remove(list, place)
            return
        end
    end
end

-- An app that is gone takes its entries with it (phone.lua).
function api.PhoneForget(app)
    for _, entry in ipairs(api.Data(app).entries) do entries[entry.token] = nil end
    api.Data(app).entries = {}
end

local listening = false

local function listen()
    if listening then return end
    listening = true
    api.Listen(ASK, answer)
    api.Listen(RUN, run)
    P.hooks[ASK].nowait = true
    api.Listen('Player.OnLeft', function(playerId)
        local gone = type(playerId) == 'number' and playerId or playerId.Id
        for token, entry in pairs(entries) do
            if entry.player == gone then entries[token] = nil end
        end
    end)
end

-- The entries' functions, the same on a stock app and on a list app --------------------------

local function find(app, id)
    for _, entry in ipairs(api.Data(app).entries) do
        if entry.view.id == id then return entry end
    end
    return nil
end

local function present(app, where)
    if api.Data(app).spec and not api.Data(app).spec.list then
        api.Fail('%s: only an app made with `list` holds entries', where)
    end
    return api.Data(app).word ~= nil or api.PhoneApps[api.Data(app).id] == app
end

-- The entry as the server is to show it now; its script is asked again if it asks.
local function send(entry, where)
    local ok, why = phone(where).setEntry(entry.token, wire(where, entry))
    if ok and asks(entry) then phone(where).askEntries(entry.player, target(entry.app)) end
    return done(ok, why)
end

local function addEntry(app, values)
    local where = 'app:AddEntry'
    plain(where, 'argument 1 (entry)', values)
    only('An entry', values, ENTRY_FIELDS)
    if not present(app, where) then return nil, 'gone' end
    local state = api.Data(app)
    state.made = (state.made or 0) + 1
    local id = values.id == nil and 'entry' .. state.made or entryId(where, values.id)
    if find(app, id) then return nil, 'exists' end
    if values.label == nil then text(where, 'label', nil, MAX_TEXT, true) end
    local entry = { app = app, player = state.player, view = { id = id, data = {} } }
    take(where, entry.view, values)
    local token, why = phone(where).addEntry(state.player, target(app), wire(where, entry))
    if not token then return nil, why end
    entry.token = tointeger(token)
    entries[entry.token] = entry
    insert(state.entries, entry)
    listen()
    if asks(entry) then phone(where).askEntries(entry.player, target(app)) end
    return id
end

local function setEntry(app, id, changes)
    local where = 'app:SetEntry'
    plain(where, 'argument 2 (changes)', changes)
    only('A change to an entry', changes, ENTRY_FIELDS)
    local entry = find(app, id)
    if entry == nil then return false, 'gone' end
    if changes.id ~= nil and changes.id ~= id then api.Fail('%s: the id of an entry stays', where) end
    take(where, entry.view, changes)
    return send(entry, where)
end

local function addMessage(app, id, value)
    local where = 'app:AddMessage'
    local entry = find(app, id)
    if entry == nil then return false, 'gone' end
    local one = message(where, 'argument 2 (message)', value)
    local ok, why = phone(where).addLine(entry.token, { mine = one.mine, text = one.text, note = one.time })
    if not ok then return false, why end
    local list = entry.view.messages or {}
    entry.view.messages = list
    insert(list, one)
    if #list > MAX_MESSAGES then remove(list, 1) end
    if not one.mine then
        entry.view.unread = true
        return send(entry, where)
    end
    return true
end

local function removeEntry(app, id)
    local entry = find(app, id)
    if entry == nil then return false end
    forget(entry)
    return phone('app:RemoveEntry').removeEntry(entry.token)
end

local function clearEntries(app)
    local list = api.Data(app).entries
    local count = #list
    for i = count, 1, -1 do removeEntry(app, list[i].view.id) end
    return count
end

for _, Class in ipairs({ PhoneApp, PhoneStockApp }) do
    Class:Method('AddEntry', addEntry)
    Class:Method('SetEntry', setEntry)
    Class:Method('RemoveEntry', removeEntry)
    Class:Method('ClearEntries', clearEntries)
    Class:Method('AddMessage', addMessage)
    Class:Method('GetEntry', function(self, id)
        local entry = find(self, id)
        return entry and entry.view
    end)
    Class:Method('GetEntries', function(self)
        local list = {}
        for i, entry in ipairs(api.Data(self).entries) do list[i] = entry.view end
        return list
    end)
    Class:Method('Refresh', function(self)
        phone('app:Refresh').askEntries(api.Data(self).player, target(self))
    end)
    Class:Method('Open', function(self)
        return done(phone('app:Open').tellApp(api.Data(self).player, target(self), 'open'))
    end)
    Class:Method('Close', function(self)
        return done(phone('app:Close').tellApp(api.Data(self).player, target(self), 'close'))
    end)
end

-- Stock apps --------------------------------------------------------------------------------

PlayerPhone:Method('GetStockApp', function(self, word)
    local where = 'phone:GetStockApp'
    api.PhoneStock(where, word)
    local takes = false
    for _, known in ipairs(phone(where).entryApps()) do takes = takes or known == word end
    if not takes then api.Fail("%s: the game's %s app takes no entries", where, word) end
    local parts = api.Data(self).parts
    local key = 'stock:' .. word
    if not parts[key] then
        parts[key] = PhoneStockApp:New({ word = word, player = api.PhonePlayerId(self), entries = {} })
    end
    return parts[key]
end)

PhoneStockApp:Property('Name', function(self) return api.Data(self).word end)
PhoneStockApp:Property('Player', function(self) return api.Player(api.Data(self).player) end)

PhoneStockApp:Method('SetTitle', function(self, title)
    local where = 'app:SetTitle'
    title = text(where, 'argument 1 (title)', title, MAX_TITLE, title ~= nil)
    return done(phone(where).stockTitle(api.Data(self).player, api.Data(self).word, title))
end)

PhoneStockApp:ToString(function(self) return 'PhoneStockApp ' .. api.Data(self).word end)

-- An app with a page ------------------------------------------------------------------------

local function paged(app, where)
    if not api.Data(app).spec.page then api.Fail('%s: only an app made with `page` has one', where) end
end

PhoneApp:Method('Send', function(self, data)
    local where = 'app:Send'
    paged(self, where)
    return done(phone(where).tellApp(api.Data(self).player, api.Data(self).id, 'message', data))
end)

PhoneApp:Method('SetFocus', function(self, focus, cursor)
    local where = 'app:SetFocus'
    paged(self, where)
    focus = api.Arg(where, 1, focus, 'boolean', 'focus')
    cursor = api.Arg(where, 2, cursor, 'boolean?', 'cursor') or false
    return done(phone(where).tellApp(api.Data(self).player, api.Data(self).id, 'focus', focus, cursor))
end)

-- Hooks -------------------------------------------------------------------------------------

-- Only the resource whose entry it is hears it.
local function ours(_, _, token)
    local entry = entries[tointeger(token) or 0]
    local who = entry and api.Player(entry.player)
    if who == nil then return end
    return who, entry.app, entry.view
end

local function withOption(playerId, app, token, option)
    local who, found, view = ours(playerId, app, token)
    if who == nil then return end
    return who, found, view, offered(entries[tointeger(token)])[tointeger(option)]
end

Phone:Hook('OnEntryPicked', { from = ours })
Phone:Hook('OnOptionPicked', { from = withOption })
Phone:Hook('OnEntryButton', { from = ours })
Phone:Hook('OnCalled', { from = ours })
Phone:Hook('OnEntryDelete', { from = ours })
Phone:Hook('OnWritten', { from = function(playerId, app, token, _, written)
    if tointeger(token) ~= 0 then
        local who, found, view = ours(playerId, app, token)
        if who == nil then return end
        return who, found, view, written
    end
    local who, found = api.Player(playerId), api.PhoneApps[tointeger(app) or -1]
    if who == nil or found == nil then return end
    return who, found, nil, written
end })
