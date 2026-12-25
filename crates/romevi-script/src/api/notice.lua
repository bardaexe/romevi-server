-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- player:Notify, player:ClearNotices and player:SetObjective (3.35): the
-- game's own notices and objective line, with a resource's words (`P.ui`, the server's `ui.rs`).
local api, P = ...
local type, tostring, pairs, select = type, tostring, pairs, select

local Player = api.Extend('Player')

local KINDS = { toast = true, tip = true, card = true, big = true, banner = true }
local MAX_TITLE, MAX_TEXT, MIN_MS, MAX_MS = 60, 200, 1000, 30000

local function ui(where)
    local found = P.ui
    if not found then api.Fail('%s: notices need the server', where) end
    return found
end

local function kind(where, index, value)
    if value == nil then return nil end
    if type(value) ~= 'string' or not KINDS[value] then
        api.Fail("%s: argument %d (kind) must be 'toast', 'tip', 'card', 'big' or 'banner', not %s", where,
            index, tostring(value))
    end
    return value
end

local function bytes(where, what, value, most)
    if #value > most then api.Fail('%s: %s is at most %d bytes, not %d', where, what, most, #value) end
    return value
end

-- The letters of a text, in any language: every byte but those that go on with a letter.
local function letters(value) return select(2, value:gsub('[^\128-\191]', '')) end

Player:Method('Notify', function(self, text, options)
    local where = 'player:Notify'
    local count = letters(api.Arg(where, 1, text, 'string', 'text'))
    if count > MAX_TEXT then
        api.Fail('%s: argument 1 (text) is at most %d letters, not %d', where, MAX_TEXT, count)
    end
    options = api.Arg(where, 2, options, 'table?', 'options') or {}
    for key in pairs(options) do
        if key ~= 'kind' and key ~= 'title' and key ~= 'duration' then
            api.Unknown('A notice option', key, { 'kind', 'title', 'duration' })
        end
    end
    local shown = kind(where, 2, options.kind) or 'tip'
    local title = api.Arg(where, 2, options.title, 'string?', 'title') or ''
    bytes(where, 'title', title, MAX_TITLE)
    local duration = api.Arg(where, 2, options.duration, 'integer?', 'duration')
    if duration ~= nil and (duration < MIN_MS or duration > MAX_MS) then
        api.Fail('%s: duration must be %d to %d milliseconds, not %d', where, MIN_MS, MAX_MS, duration)
    end
    local ok, why = ui(where).notify(self.Id, shown, title, text, duration)
    if ok then return true end
    return false, why
end)

Player:Method('ClearNotices', function(self, which)
    local where = 'player:ClearNotices'
    local ok, why = ui(where).clearNotices(self.Id, kind(where, 1, which))
    if ok then return true end
    return false, why
end)

Player:Method('SetObjective', function(self, text)
    local where = 'player:SetObjective'
    text = api.Arg(where, 1, text, 'string?', 'text')
    if text ~= nil then bytes(where, 'argument 1 (text)', text, MAX_TEXT) end
    local ok, why = ui(where).objective(self.Id, text)
    if ok then return true end
    return false, why
end)
