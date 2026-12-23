-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- AntiCheat and Exemption: what a resource reads of the players' flags, what it tells the
-- anti-cheat itself (a report, a tripwire), and what it says a player may do. The flags, the
-- signals and the exemptions are the server's (its app/guard); everything a resource set ends
-- when it stops. The server fires 'AntiCheat.OnFlag' with (player id, category, state).
--
-- An exemption's private state is { id } for one player's, or { area, what, inside } for an
-- area's: `inside` has the number of the exemption of each player who is in it.
local api, P = ...
local type, pairs, ipairs, next, pcall, tostring = type, pairs, ipairs, next, pcall, tostring

local AntiCheat = api.Group('AntiCheat')
local Exemption = api.Class('Exemption', { var = 'exemption' })

local CATEGORIES = { 'movement', 'combat', 'entity', 'economy', 'protocol', 'integrity', 'environment', 'resource' }
local ALLOWED = { 'movement', 'flight', 'speed', 'teleport', 'health', 'weapons', 'combat', 'all' }
local LEVELS = { 'note', 'suspicion', 'strong', 'proof' }
local MAX_NAME, MAX_DETAILS = 48, 1024
-- The longest an exemption with an end lasts, in milliseconds: a week.
local MAX_DURATION = 604800000

local function primitive(where, name)
    local found = P[name]
    if not found then api.Fail('%s: the anti-cheat needs the server', where) end
    return found
end

local function playerId(where, value)
    local id = api.PlayerId(value)
    if not id or id <= 0 then
        api.Fail("%s: argument 1 (player) must be a Player or a player's id", where)
    end
    return id
end

-- `value` when it is one of `words`.
local function word(where, index, value, name, words)
    api.Arg(where, index, value, 'string', name)
    for _, known in ipairs(words) do
        if known == value then return value end
    end
    api.Fail("%s: argument %d (%s) must be one of '%s', not '%s'", where, index, name,
        table.concat(words, "', '"), value)
end

local function only(options, owner, names)
    for key in pairs(options) do
        local known = false
        for _, name in ipairs(names) do known = known or key == name end
        if not known then api.Unknown(owner, key, names) end
    end
end

AntiCheat:Function('IsDetecting', function()
    return P.guardDetecting ~= nil and P.guardDetecting() == true
end)

-- Flags -----------------------------------------------------------------------------------------

AntiCheat:Function('GetFlags', function(player)
    local where = 'AntiCheat.GetFlags'
    return primitive(where, 'guardFlags')(playerId(where, player))
end)

AntiCheat:Function('GetFlag', function(player, category)
    local where = 'AntiCheat.GetFlag'
    local id = playerId(where, player)
    word(where, 2, category, 'category', CATEGORIES)
    return primitive(where, 'guardFlags')(id)[category] or 'clean'
end)

AntiCheat:Function('Clear', function(player, category)
    local where = 'AntiCheat.Clear'
    local id = playerId(where, player)
    if category ~= nil then word(where, 2, category, 'category', CATEGORIES) end
    if not api.Allowed(where, 'resource.' .. P.name, 'anticheat.clear') then
        api.Fail('%s: this resource is not allowed to clear flags; server.toml needs '
            .. 'allow = ["anticheat.clear"] under [permissions.resource.%s]', where, P.name)
    end
    return primitive(where, 'guardClear')(id, category)
end)

AntiCheat:Hook('OnFlag', {
    from = function(id, category, state)
        local player = api.Player(id)
        if player == nil then return end
        return player, { category = category, state = state }
    end,
})

-- A resource's own word ---------------------------------------------------------------------------

AntiCheat:Function('Report', function(player, name, options)
    local where = 'AntiCheat.Report'
    local id = playerId(where, player)
    api.Arg(where, 2, name, 'string', 'name')
    if #name < 1 or #name > MAX_NAME or name:find('%c') then
        api.Fail('%s: argument 2 (name) must be 1 to %d bytes on one line', where, MAX_NAME)
    end
    options = api.Arg(where, 3, options, 'table?', 'options') or {}
    only(options, 'A report option', { 'level', 'details' })
    local level, details = 'suspicion', nil
    if options.level ~= nil then level = word(where, 3, options.level, 'options.level', LEVELS) end
    if options.details ~= nil then
        local ok, text = pcall(api.Public('Json').Encode, options.details)
        if not ok then api.Fail('%s: argument 3 (options.details) is no data: %s', where, tostring(text)) end
        if #text > MAX_DETAILS then
            api.Fail('%s: argument 3 (options.details) is %d bytes as JSON, and at most %d go', where,
                #text, MAX_DETAILS)
        end
        details = text
    end
    return primitive(where, 'guardReport')(id, name, level, details)
end)

AntiCheat:Function('SetTripwire', function(name)
    local where = 'AntiCheat.SetTripwire'
    api.Arg(where, 1, name, 'string', 'name')
    if #name < 1 or #name > 64 or not name:match('^[%w_%-%.:/]+$') then
        api.Fail("%s: '%s' cannot be a callback's name: 1 to 64 letters, digits, "
            .. '`_`, `-`, `.`, `:` or `/`', where, name)
    end
    P.nuiTripwire(name)
end)

-- Exemptions --------------------------------------------------------------------------------------

local function duration(where, options)
    options = api.Arg(where, 3, options, 'table?', 'options') or {}
    only(options, 'An exemption option', { 'duration' })
    if options.duration == nil then return nil end
    local ms = api.Arg(where, 3, options.duration, 'integer', 'options.duration')
    if ms < 1 or ms > MAX_DURATION then
        api.Fail('%s: argument 3 (options.duration) must be 1 to %d milliseconds, not %d', where,
            MAX_DURATION, ms)
    end
    return ms
end

local function exempt(where, id, what, ms)
    local number, why = primitive(where, 'guardExempt')(id, what, ms)
    if not number and why == 'limit' then
        api.Fail('%s: this resource holds as many exemptions as it may (4096); end some first', where)
    end
    return number
end

local function object(number)
    return Exemption:Cached(number, function() return Exemption:New({ id = number }) end)
end

AntiCheat:Function('Exempt', function(player, what, options)
    local where = 'AntiCheat.Exempt'
    local id = playerId(where, player)
    word(where, 2, what, 'what', ALLOWED)
    local number = exempt(where, id, what, duration(where, options))
    return number and object(number) or nil
end)

AntiCheat:Function('GetExemptions', function(player)
    local where = 'AntiCheat.GetExemptions'
    local list = {}
    for i, active in ipairs(primitive(where, 'guardExemptions')(playerId(where, player))) do
        list[i] = object(active.id)
    end
    return list
end)

local areas = {}   -- Area -> { [Exemption] = true }: this resource's exempted areas
local listening = false

local function enter(state, player)
    if state.inside[player.Id] then return end
    state.inside[player.Id] = exempt('AntiCheat.ExemptArea', player.Id, state.what, nil)
end

local function leave(state, id)
    local number = state.inside[id]
    state.inside[id] = nil
    if number then P.guardExemptionEnd(number) end
end

-- Follows who comes into the exempted areas and goes, from the first one on.
local function listen()
    if listening then return end
    listening = true
    api.Listen('Area.OnEntered', function(area, player)
        for exemption in pairs(areas[area] or {}) do enter(api.Data(exemption), player) end
    end)
    api.Listen('Area.OnLeft', function(area, player)
        for exemption in pairs(areas[area] or {}) do leave(api.Data(exemption), player.Id) end
    end)
end

local function endArea(exemption)
    local state = api.Data(exemption)
    local held = areas[state.area]
    if not held or not held[exemption] then return false end
    held[exemption] = nil
    if next(held) == nil then areas[state.area] = nil end
    for id in pairs(state.inside) do leave(state, id) end
    return true
end

-- An area was deleted (area.lua): what it exempted ends.
function api.AreaDeleted(area)
    for exemption in pairs(areas[area] or {}) do endArea(exemption) end
end

AntiCheat:Function('ExemptArea', function(area, what)
    local where = 'AntiCheat.ExemptArea'
    api.Arg(where, 1, area, 'Area', 'area')
    word(where, 2, what, 'what', ALLOWED)
    primitive(where, 'guardExempt')
    listen()
    local state = { area = area, what = what, inside = {} }
    local exemption = Exemption:New(state)
    areas[area] = areas[area] or {}
    areas[area][exemption] = true
    for _, player in ipairs(area:GetPlayers()) do enter(state, player) end
    return exemption
end)

Exemption:Method('End', function(self)
    local state = api.Data(self)
    if state.area then return endArea(self) end
    return P.guardExemptionEnd(state.id) == true
end)

Exemption:Method('IsActive', function(self)
    local state = api.Data(self)
    if state.area then return areas[state.area] ~= nil and areas[state.area][self] == true end
    return P.guardExemptionActive(state.id) == true
end)

Exemption:ToString(function(self)
    local state = api.Data(self)
    if state.area then return ('Exemption (%s in %s)'):format(state.what, tostring(state.area)) end
    return 'Exemption ' .. state.id
end)
