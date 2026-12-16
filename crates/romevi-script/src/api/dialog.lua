-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: GPL-3.0-or-later

-- Dialog (3.34): a question to one player with up to five answers, in the game's own list menu
-- (the text as a card above it). The server keeps one dialog a player (`P.ui`, the server's
-- `ui.rs`) and checks an answer against the choices it sent; the answer settles the promise
-- `Dialog.Ask` returned, through the internal hook `romevi:dialogAnswered`.
local api, P = ...
local type, ipairs, pairs = type, ipairs, pairs

local Dialog = api.Group('Dialog')
local waiting = {}   -- dialog id -> promise, this resource's
local listening = false

local MAX_TITLE, MAX_TEXT, MAX_CHOICE, MAX_CHOICES = 60, 200, 60, 5

local function ui(where)
    local found = P.ui
    if not found then api.Fail('%s: dialogs need the server', where) end
    return found
end

local function answered(id, _, choice, left)
    local promise = waiting[id]
    if promise == nil then return end
    waiting[id] = nil
    if left then
        api.Data(promise).handled = true
        api.Reject(promise, api.Quiet('the player left before answering'))
    else
        api.Resolve(promise, choice)
    end
end

local function text(where, what, value, most)
    if value == nil then return '' end
    if type(value) ~= 'string' then
        api.Fail('%s: %s must be a string, not %s', where, what, api.ClassOf(value) or type(value))
    end
    if #value > most then api.Fail('%s: %s is at most %d bytes, not %d', where, what, most, #value) end
    return value
end

Dialog:Function('Ask', function(player, options)
    local where = 'Dialog.Ask'
    api.Arg(where, 1, player, 'Player', 'player')
    api.Arg(where, 2, options, 'table', 'options')
    for key in pairs(options) do
        if key ~= 'title' and key ~= 'text' and key ~= 'choices' and key ~= 'timeout' then
            api.Unknown('A dialog option', key, { 'title', 'text', 'choices', 'timeout' })
        end
    end
    local choices = options.choices or { 'Yes', 'No' }
    if type(choices) ~= 'table' or api.ClassOf(choices) or #choices < 1 or #choices > MAX_CHOICES then
        api.Fail('%s: choices must be a list of 1 to %d labels', where, MAX_CHOICES)
    end
    for i, choice in ipairs(choices) do
        if type(choice) ~= 'string' or #choice < 1 or #choice > MAX_CHOICE then
            api.Fail('%s: choice %d must be 1 to %d bytes of text', where, i, MAX_CHOICE)
        end
    end
    local timeout = api.Arg(where, 2, options.timeout, 'integer?', 'timeout')
    if timeout ~= nil and timeout <= 0 then
        api.Fail('%s: timeout must be more than 0 milliseconds, not %d', where, timeout)
    end
    local title = text(where, 'title', options.title, MAX_TITLE)
    local body = text(where, 'text', options.text, MAX_TEXT)
    local id, why = ui(where).dialogAsk(player.Id, title, body, choices, timeout)
    if not id then return false, why end
    if not listening then
        listening = true
        api.Listen('romevi:dialogAnswered', answered, where)
    end
    local promise = api.NewPromise()
    waiting[id] = promise
    return promise
end)

Dialog:Function('Close', function(player)
    api.Arg('Dialog.Close', 1, player, 'Player', 'player')
    return ui('Dialog.Close').dialogClose(player.Id)
end)
