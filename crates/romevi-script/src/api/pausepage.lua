-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- PausePage (3.43): a page of sections and rows in the game's own pause (Esc) menu. The server
-- keeps the page, each player's own version of a row and the values they set (`P.ui`); a game is
-- sent only what its player sees, and what it reports is checked against that before a hook runs.
--
-- A page is its resource's. Its private state is { id, title, description, back, sections, byId,
-- changes }: `sections` a list of { id, title, rows }, `byId` the rows by id, `changes[playerId]`
-- the changes SetRowFor made for that player, by row id. A row's `data` never leaves this file.
local api, P = ...
local type, mathtype, floor, ipairs, pairs, next, sort, tostring, insert, remove =
    type, math.type, math.floor, ipairs, pairs, next, table.sort, tostring, table.insert, table.remove

local PausePage = api.Class('PausePage', { var = 'page' })
local mine = {}    -- id -> PausePage, this resource's
local deleted = {} -- id -> PausePage deleted, until its last OnClosed is heard

local MAX_TITLE, MAX_LABEL, MAX_TEXT, MAX_CHOICE, MAX_ID = 40, 60, 200, 40, 32
local MAX_SECTIONS, MAX_ROWS, MIN_CHOICES, MAX_CHOICES, MAX_SLIDER = 8, 64, 2, 16, 10

local function ui(where)
    local found = P.ui
    if not found then api.Fail('%s: the pause menu needs the server', where) end
    return found
end

local function words(value) return api.ClassOf(value) or type(value) end

local function text(where, what, value, least, most)
    if type(value) ~= 'string' then
        api.Fail('%s: %s must be a string, not %s', where, what, words(value))
    end
    if #value < least or #value > most then
        api.Fail('%s: %s must be %d to %d bytes, not %d', where, what, least, most, #value)
    end
    return value
end

local function plain(where, what, value)
    if type(value) ~= 'table' or api.ClassOf(value) then
        api.Fail('%s: %s must be a table, not %s', where, what, words(value))
    end
    return value
end

local function known(what, value, keys)
    for key in pairs(value) do
        local found = false
        for _, name in ipairs(keys) do found = found or name == key end
        if not found then api.Unknown(what, key, keys) end
    end
end

-- Values -------------------------------------------------------------------------------------
-- What scripts see (a boolean, 0 to 10, a choice's number) and what the server keeps (a number).

local KINDS = { action = false, text = false, page = false, toggle = true, slider = true, choice = true }

local function whole(value)
    if mathtype(value) == 'float' and value == floor(value) then return floor(value) end
    return mathtype(value) == 'integer' and value or nil
end

-- `value` as the row's kind has it, checked; the kind's own first value for nil.
local function checked(where, what, kind, value, choices)
    if not KINDS[kind] then
        if value ~= nil then api.Fail("%s: %s is for 'toggle', 'slider' and 'choice' rows, not '%s'", where, what, kind) end
        return nil
    end
    if kind == 'toggle' then
        if value == nil then return false end
        if type(value) ~= 'boolean' then api.Fail('%s: %s must be a boolean, not %s', where, what, words(value)) end
        return value
    end
    local low, high = 0, MAX_SLIDER
    if kind == 'choice' then low, high = 1, #choices end
    if value == nil then return low end
    local number = whole(value)
    if not number or number < low or number > high then
        api.Fail('%s: %s must be a whole number, %d to %d, not %s', where, what, low, high, tostring(value))
    end
    return number
end

local function kept(kind, value)
    if kind == 'toggle' then return value and 1 or 0 end
    return value or 0
end

local function given(kind, value)
    if not KINDS[kind] or value == nil then return nil end
    if kind == 'toggle' then return value == 1 end
    return value
end

-- Rows ---------------------------------------------------------------------------------------

local ROW_KEYS = { 'id', 'kind', 'label', 'description', 'disabled', 'hidden', 'value', 'choices', 'page', 'data' }
local CHANGE_KEYS = { 'label', 'description', 'disabled', 'hidden', 'value', 'choices', 'page' }
local OWN_KEYS = { 'label', 'description', 'disabled', 'hidden', 'choices', 'page' }

local function choices(where, what, kind, value)
    if kind ~= 'choice' then
        if value ~= nil then api.Fail("%s: %s is for a 'choice' row, not '%s'", where, what, kind) end
        return nil
    end
    plain(where, what, value)
    api.WholeList(where, what, value)
    if #value < MIN_CHOICES or #value > MAX_CHOICES then
        api.Fail('%s: %s must be %d to %d texts, not %d', where, what, MIN_CHOICES, MAX_CHOICES, #value)
    end
    local list = {}
    for i, choice in ipairs(value) do list[i] = text(where, what .. ' ' .. i, choice, 1, MAX_CHOICE) end
    return list
end

local function target(where, what, kind, value)
    if kind ~= 'page' then
        if value ~= nil then api.Fail("%s: %s is for a 'page' row, not '%s'", where, what, kind) end
        return nil
    end
    if not api.Is(value, 'PausePage') then
        api.Fail('%s: %s must be a PausePage, not %s', where, what, words(value))
    end
    return value
end

-- A row, checked and copied.
local function row(where, what, value)
    plain(where, what, value)
    known('A pause page row', value, ROW_KEYS)
    local kind = value.kind
    if KINDS[kind] == nil then
        api.Fail("%s: %s kind must be 'action', 'text', 'toggle', 'slider', 'choice' or 'page', not %s", where, what,
            tostring(kind))
    end
    local list = choices(where, what .. ' choices', kind, value.choices)
    return {
        id = text(where, what .. ' id', value.id, 1, MAX_ID),
        kind = kind,
        label = text(where, what .. ' label', value.label, 1, MAX_LABEL),
        description = value.description and text(where, what .. ' description', value.description, 0, MAX_TEXT),
        disabled = api.Arg(where, 1, value.disabled, 'boolean?', 'disabled') == true,
        hidden = api.Arg(where, 1, value.hidden, 'boolean?', 'hidden') == true,
        choices = list,
        value = checked(where, what .. ' value', kind, value.value, list),
        page = target(where, what .. ' page', kind, value.page),
        data = value.data,
    }
end

-- Changes to a row of `kind`, checked and copied.
local function changes(where, what, of, value, keys)
    plain(where, what, value)
    known('A change to a pause page row', value, keys)
    local out = {}
    if value.label ~= nil then out.label = text(where, what .. '.label', value.label, 1, MAX_LABEL) end
    if value.description ~= nil then
        out.description = text(where, what .. '.description', value.description, 0, MAX_TEXT)
    end
    out.disabled = api.Arg(where, 2, value.disabled, 'boolean?', 'disabled')
    out.hidden = api.Arg(where, 2, value.hidden, 'boolean?', 'hidden')
    if value.choices ~= nil then out.choices = choices(where, what .. '.choices', of.kind, value.choices) end
    if value.page ~= nil then out.page = target(where, what .. '.page', of.kind, value.page) end
    if value.value ~= nil then
        out.value = checked(where, what .. '.value', of.kind, value.value, out.choices or of.choices)
    end
    return out
end

local function copy(of, change, value)
    local out = {}
    for key, field in pairs(of) do out[key] = field end
    if change then
        for key, field in pairs(change) do out[key] = field end
    end
    if out.choices then
        local list = {}
        for i, choice in ipairs(out.choices) do list[i] = choice end
        out.choices = list
    end
    if value ~= nil then out.value = value end
    return out
end

-- The sections, checked and copied, and their rows by id.
local function sections(where, list)
    plain(where, 'sections', list)
    api.WholeList(where, 'sections', list)
    if #list < 1 or #list > MAX_SECTIONS then
        api.Fail('%s: a page has 1 to %d sections, not %d', where, MAX_SECTIONS, #list)
    end
    local out, byId, count = {}, {}, 0
    for i, value in ipairs(list) do
        local what = 'section ' .. i
        plain(where, what, value)
        known('A pause page section', value, { 'id', 'title', 'rows' })
        plain(where, what .. ' rows', value.rows)
        api.WholeList(where, what .. ' rows', value.rows)
        local section = {
            id = value.id and text(where, what .. ' id', value.id, 1, MAX_ID),
            title = value.title and text(where, what .. ' title', value.title, 0, MAX_TITLE) or '',
            rows = {},
        }
        for j, given_row in ipairs(value.rows) do
            local made = row(where, what .. ' row ' .. j, given_row)
            if byId[made.id] then api.Fail('%s: two rows have the id %s', where, made.id) end
            count = count + 1
            section.rows[j], byId[made.id] = made, made
        end
        out[i] = section
    end
    if count > MAX_ROWS then api.Fail('%s: a page has at most %d rows, not %d', where, MAX_ROWS, count) end
    return out, byId, count
end

-- The page as the server keeps it: no data.
local function wire(state)
    local list = {}
    for i, section in ipairs(state.sections) do
        local rows = {}
        for j, of in ipairs(section.rows) do
            rows[j] = {
                id = of.id,
                kind = of.kind,
                label = of.label,
                description = of.description or '',
                disabled = of.disabled,
                hidden = of.hidden,
                value = kept(of.kind, of.value),
                choices = of.choices,
                page = of.page and of.page.Id,
            }
        end
        list[i] = { title = section.title, rows = rows }
    end
    return { title = state.title, description = state.description, back = state.back, sections = list }
end

-- The page ---------------------------------------------------------------------------------------

PausePage:Function('Create', function(options)
    local where = 'PausePage.Create'
    api.Arg(where, 1, options, 'table', 'options')
    known('A pause page option', options, { 'title', 'description', 'sections', 'backLabel' })
    local list, byId = sections(where, options.sections)
    local state = {
        title = text(where, 'title', options.title, 1, MAX_TITLE),
        description = options.description and text(where, 'description', options.description, 0, MAX_TEXT) or '',
        back = options.backLabel and text(where, 'backLabel', options.backLabel, 1, MAX_TITLE) or 'Back',
        sections = list,
        byId = byId,
        changes = {},
    }
    local id, why = ui(where).pausePageCreate(wire(state))
    if not id then return false, why end
    state.id = id
    local page = PausePage:New(state)
    mine[id] = page
    return page
end)

PausePage:Function('Get', function(id)
    return mine[api.Arg('PausePage.Get', 1, id, 'integer', 'id')]
end)

PausePage:Function('All', function()
    local ids = {}
    for id in pairs(mine) do ids[#ids + 1] = id end
    sort(ids)
    local list = {}
    for i, id in ipairs(ids) do list[i] = mine[id] end
    return list
end)

PausePage:Function('GetOpen', function(player)
    local where = 'PausePage.GetOpen'
    api.Arg(where, 1, player, 'Player', 'player')
    local id = ui(where).pausePageOf(player.Id)
    return id and mine[id] or nil
end)

PausePage:Property('Id', function(self) return api.Data(self).id end)
PausePage:Method('GetTitle', function(self) return api.Data(self).title end)
PausePage:Method('GetDescription', function(self) return api.Data(self).description end)

PausePage:Method('GetSections', function(self)
    local list = {}
    for i, section in ipairs(api.Data(self).sections) do
        local rows = {}
        for j, of in ipairs(section.rows) do rows[j] = copy(of) end
        list[i] = { id = section.id, title = section.title, rows = rows }
    end
    return list
end)

PausePage:Method('GetRow', function(self, id)
    local of = api.Data(self).byId[api.Arg('page:GetRow', 1, id, 'string', 'id')]
    return of and copy(of) or nil
end)

-- The row with this id, or an error that says the page has none.
local function rowOf(where, state, id)
    api.Arg(where, 1, id, 'string', 'id')
    local of = state.byId[id]
    if of == nil then api.Fail('%s: the page has no row %s', where, id) end
    return of
end

local function valueFor(where, state, of, playerId)
    return given(of.kind, ui(where).pausePageValue(state.id, playerId, of.id))
end

PausePage:Method('GetValue', function(self, id, player)
    local where = 'page:GetValue'
    local state = api.Data(self)
    local of = rowOf(where, state, id)
    api.Arg(where, 2, player, 'Player', 'player')
    if mine[state.id] ~= self then return nil end
    return valueFor(where, state, of, player.Id)
end)

-- Edits ------------------------------------------------------------------------------------------

-- The server has the page as it is here now; false when it was deleted.
local function push(self, where)
    local state = api.Data(self)
    if mine[state.id] ~= self or not ui(where).pausePageSet(state.id, wire(state)) then return false, 'gone' end
    return true
end

PausePage:Method('SetTitle', function(self, title)
    api.Data(self).title = text('page:SetTitle', 'argument 1 (title)', title, 1, MAX_TITLE)
    return push(self, 'page:SetTitle')
end)

PausePage:Method('SetDescription', function(self, description)
    api.Data(self).description = text('page:SetDescription', 'argument 1 (description)', description, 0, MAX_TEXT)
    return push(self, 'page:SetDescription')
end)

PausePage:Method('SetSections', function(self, list)
    local state = api.Data(self)
    state.sections, state.byId = sections('page:SetSections', list)
    for _, own in pairs(state.changes) do
        for id in pairs(own) do
            if not state.byId[id] then own[id] = nil end
        end
    end
    return push(self, 'page:SetSections')
end)

PausePage:Method('SetRow', function(self, id, change)
    local where = 'page:SetRow'
    local state = api.Data(self)
    local of = rowOf(where, state, id)
    local changed = changes(where, 'argument 2 (changes)', of, change, CHANGE_KEYS)
    for key, value in pairs(changed) do of[key] = value end
    if of.kind == 'choice' and of.value > #of.choices then of.value = #of.choices end
    local ok, why = push(self, where)
    if ok and changed.value ~= nil then ui(where).pausePageSetValue(state.id, nil, id, kept(of.kind, of.value)) end
    return ok, why
end)

PausePage:Method('SetRowFor', function(self, player, id, change)
    local where = 'page:SetRowFor'
    api.Arg(where, 1, player, 'Player', 'player')
    local state = api.Data(self)
    api.Arg(where, 2, id, 'string', 'id')
    local of = rowOf(where, state, id)
    local own = change ~= nil and changes(where, 'argument 3 (changes)', of, change, OWN_KEYS) or nil
    if mine[state.id] ~= self then return false, 'gone' end
    local sent = own and copy(own)
    if sent and sent.page then sent.page = sent.page.Id end
    if not ui(where).pausePageRowFor(state.id, player.Id, id, sent) then return false, 'gone' end
    -- Those of players who left go now and then.
    for playerId in pairs(state.changes) do
        if not api.Player(playerId) then state.changes[playerId] = nil end
    end
    local rows = state.changes[player.Id] or {}
    rows[id] = own
    state.changes[player.Id] = next(rows) and rows or nil
    return true
end)

PausePage:Method('SetValue', function(self, id, value, player)
    local where = 'page:SetValue'
    local state = api.Data(self)
    local of = rowOf(where, state, id)
    api.Arg(where, 3, player, 'Player?', 'player')
    if not KINDS[of.kind] then api.Fail("%s: a '%s' row has no value", where, of.kind) end
    if value == nil then api.Fail('%s: argument 2 (value) is missing', where) end
    local own = player and (state.changes[player.Id] or {})[id]
    value = checked(where, 'argument 2 (value)', of.kind, value, own and own.choices or of.choices)
    if mine[state.id] ~= self then return false, 'gone' end
    if not player then of.value = value end
    if not ui(where).pausePageSetValue(state.id, player and player.Id, id, kept(of.kind, value)) then
        return false, 'gone'
    end
    return true
end)

-- The section with this id or number.
local function sectionOf(where, index, state, wanted)
    if type(wanted) == 'string' then
        for _, section in ipairs(state.sections) do
            if section.id == wanted then return section end
        end
    end
    local found = whole(wanted) and state.sections[whole(wanted)]
    if not found then api.Fail('%s: argument %d (section): the page has no section %s', where, index, tostring(wanted)) end
    return found
end

local function place(where, index, position, count)
    if position == nil then return count + 1 end
    position = api.Arg(where, index, position, 'integer', 'position')
    if position < 1 or position > count + 1 then
        api.Fail('%s: argument %d (position) must be 1 to %d, not %d', where, index, count + 1, position)
    end
    return position
end

-- Take the row out of its section; the section it was in and its place.
local function take(state, of)
    for _, section in ipairs(state.sections) do
        for i, found in ipairs(section.rows) do
            if found == of then
                remove(section.rows, i)
                return section, i
            end
        end
    end
end

PausePage:Method('AddRow', function(self, section, value, position)
    local where = 'page:AddRow'
    local state = api.Data(self)
    local into = sectionOf(where, 1, state, section)
    local made = row(where, 'argument 2 (row)', value)
    if state.byId[made.id] then api.Fail('%s: the page has a row %s already', where, made.id) end
    local count = 0
    for _ in pairs(state.byId) do count = count + 1 end
    if count >= MAX_ROWS then api.Fail('%s: a page has at most %d rows', where, MAX_ROWS) end
    insert(into.rows, place(where, 3, position, #into.rows), made)
    state.byId[made.id] = made
    return push(self, where)
end)

PausePage:Method('RemoveRow', function(self, id)
    local where = 'page:RemoveRow'
    local state = api.Data(self)
    take(state, rowOf(where, state, id))
    state.byId[id] = nil
    for _, rows in pairs(state.changes) do rows[id] = nil end
    return push(self, where)
end)

PausePage:Method('MoveRow', function(self, id, position, section)
    local where = 'page:MoveRow'
    local state = api.Data(self)
    local of = rowOf(where, state, id)
    api.Arg(where, 2, position, 'integer', 'position')
    local into = section ~= nil and sectionOf(where, 3, state, section) or nil
    local from, was = take(state, of)
    into = into or from
    if position < 1 or position > #into.rows + 1 then
        insert(from.rows, was, of)
        api.Fail('%s: argument 2 (position) must be 1 to %d, not %d', where, #into.rows + (into == from and 0 or 1),
            position)
    end
    insert(into.rows, position, of)
    return push(self, where)
end)

-- On screen --------------------------------------------------------------------------------------

PausePage:Method('Open', function(self, player)
    local where = 'page:Open'
    api.Arg(where, 1, player, 'Player', 'player')
    local state = api.Data(self)
    if mine[state.id] ~= self then return false, 'gone' end
    local ok, why = ui(where).pausePageOpen(state.id, player.Id)
    if ok then return true end
    return false, why
end)

PausePage:Method('Close', function(self, player)
    local where = 'page:Close'
    api.Arg(where, 1, player, 'Player?', 'player')
    return ui(where).pausePageClose(api.Data(self).id, player and player.Id)
end)

PausePage:Method('GetPlayers', function(self)
    local list = {}
    for _, playerId in ipairs(ui('page:GetPlayers').pausePagePlayers(api.Data(self).id)) do
        local player = api.Player(playerId)
        if player then list[#list + 1] = player end
    end
    return list
end)

PausePage:Method('IsOpenFor', function(self, player)
    local where = 'page:IsOpenFor'
    api.Arg(where, 1, player, 'Player', 'player')
    for _, playerId in ipairs(ui(where).pausePagePlayers(api.Data(self).id)) do
        if playerId == player.Id then return true end
    end
    return false
end)

PausePage:Method('Delete', function(self)
    local state = api.Data(self)
    if mine[state.id] ~= self then return false end
    -- It is still found by its id until OnClosed ran for everyone who has it open.
    state.closing = #ui('page:Delete').pausePagePlayers(state.id)
    if state.closing > 0 then deleted[state.id] = self end
    mine[state.id] = nil
    return ui('page:Delete').pausePageDelete(state.id)
end)

-- Hooks ------------------------------------------------------------------------------------------

-- The page, the player and the row as that player was shown it.
local function reported(id, playerId, rowId, value)
    local page, player = mine[id], api.Player(playerId)
    if page == nil or player == nil then return end
    local state = api.Data(page)
    local of = state.byId[rowId]
    if of == nil then return end
    if value == nil then value = valueFor('PausePage', state, of, playerId) end
    return page, player, copy(of, (state.changes[playerId] or {})[rowId], value)
end

PausePage:Hook('OnSelected', { from = function(id, playerId, rowId, index)
    local page, player, of = reported(id, playerId, rowId)
    if page == nil then return end
    return page, player, { row = of, index = index }
end })

PausePage:Hook('OnChanged', { from = function(id, playerId, rowId, value, previous)
    local of = mine[id] and api.Data(mine[id]).byId[rowId]
    if of == nil then return end
    local now = given(of.kind, value)
    local page, player, shown = reported(id, playerId, rowId, now)
    if page == nil then return end
    return page, player, { row = shown, value = now, previous = given(of.kind, previous) }
end })

PausePage:Hook('OnOpened', { from = function(id, playerId)
    local page, player = mine[id], api.Player(playerId)
    if page == nil or player == nil then return end
    return page, player
end })

PausePage:Hook('OnClosed', { from = function(id, playerId, reason)
    local page, player = mine[id] or deleted[id], api.Player(playerId)
    if page == nil then return end
    if deleted[id] then
        local state = api.Data(page)
        state.closing = state.closing - 1
        if state.closing <= 0 then deleted[id] = nil end
    end
    if player == nil then return end
    return page, player, reason
end })

PausePage:ToString(function(self) return 'PausePage ' .. api.Data(self).id end)
