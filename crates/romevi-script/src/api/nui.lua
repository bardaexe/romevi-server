-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Nui (3.26): a resource's page in a player's game (`ui_page`), from the server. Messages go to
-- the page's `Nui.onMessage`; the page's `Nui.call(name, data)` is answered by the handler of
-- `Nui.OnCallback(name, fn)`, which runs as a thread and answers with what it returns. classes/nui.rs
-- has the primitives and the way in (Runtime::nui_hook); the page's own object is in the
-- bridge every page is given.
local api, P = ...
local type, pcall, error, rawget, rawset, rawequal, tostring = type, pcall, error, rawget, rawset,
    rawequal, tostring
local mathtype, floor, tointeger = math.type, math.floor, math.tointeger

local Nui = api.Group('Nui')
local Player = api.Public('Player')

-- A Player or a player's id: the id.
local function playerId(where, value)
    if api.Is(value, 'Player') then return value.Id end
    if mathtype(value) == 'float' and value == floor(value) then value = tointeger(value) end
    if mathtype(value) ~= 'integer' or value < 1 then
        api.Fail("%s: argument 1 (player) must be a Player or a player's id, not %s", where,
            value == nil and 'nothing' or (api.ClassOf(value) or tostring(value)))
    end
    return value
end

-- `data` as nuiSend takes it: what Json.Encode takes (vectors too), and the error says where.
local function plain(where, data)
    local ok, made = pcall(api.PlainJson, data)
    if not ok then
        api.Fail('%s: %s', where, (tostring(made):gsub('^.-Json%.Encode: ', '')))
    end
    return made
end

Nui:Function('Send', function(player, data)
    local id = playerId('Nui.Send', player)
    local sent, why = P.nuiSend(id, plain('Nui.Send', data))
    if why then api.Fail('Nui.Send: %s', why) end
    return sent
end)

Nui:Function('SendAll', function(data)
    local _, why = P.nuiSend(-1, plain('Nui.SendAll', data))
    if why then api.Fail('Nui.SendAll: %s', why) end
end)

Nui:Function('SetFocus', function(player, focus, cursor)
    local id = playerId('Nui.SetFocus', player)
    api.Arg('Nui.SetFocus', 2, focus, 'boolean', 'focus')
    api.Arg('Nui.SetFocus', 3, cursor, 'boolean?', 'cursor')
    local done, why = P.nuiFocus(id, focus, cursor == true)
    if why then api.Fail('Nui.SetFocus: %s', why) end
    return done
end)

local function callbackName(name, where)
    where = where or 'Nui.OnCallback'
    api.Arg(where, 1, name, 'string', 'name')
    if #name < 1 or #name > 64 or not name:match('^[%w_%-%.:/]+$') then
        api.Fail("%s: '%s' cannot be a callback's name: 1 to 64 letters, digits, "
            .. '`_`, `-`, `.`, `:` or `/`', where, name)
    end
    return name
end

-- A callback's limit: `count` nil lifts it, else 1 to MAX_CALLS in 1 to MAX_WINDOW milliseconds.
local MAX_CALLS, MAX_WINDOW = 10000, 3600000

Nui:Function('SetCallbackLimit', function(name, count, ms)
    local where = 'Nui.SetCallbackLimit'
    api.Arg(where, 1, name, 'string', 'name')
    count = api.Arg(where, 2, count, 'integer?', 'count')
    if count ~= nil then
        ms = api.Arg(where, 3, ms, 'integer', 'milliseconds')
        if count < 1 or count > MAX_CALLS then
            api.Fail('%s: argument 2 (count) must be 1 to %d, not %d', where, MAX_CALLS, count)
        end
        if ms < 1 or ms > MAX_WINDOW then
            api.Fail('%s: argument 3 (milliseconds) must be 1 to %d, not %d', where, MAX_WINDOW, ms)
        end
    end
    P.nuiLimit(callbackName(name, where), count, ms)
end)

-- The most a page's packet carries (romevi_session's MAX_PACKET), in bytes.
local MAX_SIZE = 262144

Nui:Function('SetCallbackSize', function(name, bytes)
    local where = 'Nui.SetCallbackSize'
    api.Arg(where, 1, name, 'string', 'name')
    bytes = api.Arg(where, 2, bytes, 'integer?', 'bytes')
    if bytes ~= nil and (bytes < 1 or bytes > MAX_SIZE) then
        api.Fail('%s: argument 2 (bytes) must be 1 to %d, not %d', where, MAX_SIZE, bytes)
    end
    P.nuiSize(callbackName(name, where), bytes)
end)

-- Rust fires 'Nui.OnCallback <name>' with (resource, player id, data, reply) for the resource
-- whose page called; `reply(ok, data)` answers the page once, or gives why `data` is not
-- JSON.
Nui:Hook('OnCallback', {
    key = function(name) return callbackName(name) end,
    from = function(resource, id, data, reply)
        if resource ~= P.name then return end
        return Player.Get(id) or id, data, reply
    end,
})

-- Rust fires 'Nui.OnFocusLost' with (resource, player id) when the player took the keyboard and
-- mouse back from a resource's page (Runtime::nui_released); only that resource hears it.
Nui:Hook('OnFocusLost', {
    from = function(resource, id)
        if resource ~= P.name then return end
        return Player.Get(id) or id
    end,
})

-- The handler's result is the answer, so the registered function wraps it.
local register = rawget(Nui.Public, 'OnCallback')
rawset(Nui.Public, 'OnCallback', function(name, fn, ...)
    if rawequal(name, Nui.Public) then
        api.Fail('Nui.OnCallback: call it with a dot: Nui.OnCallback(name, function(player, data) end)')
    end
    callbackName(name)
    api.Arg('Nui.OnCallback', 2, fn, 'function', 'handler')
    return register(name, function(player, data, reply)
        local ok, answer = pcall(fn, player, data)
        if not ok then
            reply(false)
            error(answer, 0)
        end
        local fits, made = pcall(api.PlainJson, answer)
        local why = not fits and made or reply(true, made)
        if why then
            reply(false)
            api.Fail("Nui.OnCallback '%s': the answer %s", name, (tostring(why):gsub('^.-Json%.Encode: ', '')))
        end
    end)
end)
