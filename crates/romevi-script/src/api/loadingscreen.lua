-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- `player.LoadingScreen` (PlayerLoadingScreen, 3.51): the screen over a player's game while they join,
-- as resources keep it up, end it early, show it again and set its line; and the hooks of
-- `LoadingScreen`. The server keeps who holds it (P.screenShow and the rest); the player's game says
-- when it is there, which settles the promises through the internal hook `romevi:skyTold`.
--
-- For skycamera.lua: api.SkyPromise(where, token, why) is the promise of a call's token, or one
-- rejected with `why`; api.SkyNumber(where, index, name, value, least, most) a number of the options
-- in argument `index`; api.SkyPart(class, name) the player's property `name`, one object of `class`
-- for each player; api.SkyPlayer(part) that player's id, and whether they are here;
-- api.SkyHookPlayer(id) the player a hook hears of.
local api, P = ...
local pairs, setmetatable = pairs, setmetatable

local LoadingScreen = api.Group('LoadingScreen')
local PlayerLoadingScreen = api.Class('PlayerLoadingScreen', { var = 'loadingScreen' })
local MAX_TEXT = 120
local MIN_LIMIT, MAX_LIMIT = 1, 900

local waiting = {}   -- token -> promise, this resource's
local listening = false

-- What is no error of a script's: they left, a newer call took its place, an older game.
local QUIET = { gone = true, replaced = true, unsupported = true }

local function rejected(promise, why)
    if QUIET[why] then api.Data(promise).handled = true end
    api.Reject(promise, why)
    return promise
end

local function settled(token, why)
    local promise = waiting[token]
    if promise == nil then return end
    waiting[token] = nil
    if why then rejected(promise, why) else api.Resolve(promise) end
end

function api.SkyPromise(where, token, why)
    local promise = api.NewPromise()
    if not token then return rejected(promise, why or 'unsupported') end
    if not listening then
        listening = true
        api.Listen('romevi:skyTold', settled, where)
    end
    waiting[token] = promise
    return promise
end

function api.SkyNumber(where, index, name, value, least, most)
    if value == nil then return nil end
    api.Arg(where, index, value, 'number', name)
    if not (value >= least and value <= most) then
        api.Fail('%s: %s must be %s to %s, not %s', where, name, least, most, value)
    end
    return value + 0.0
end

function api.SkyPart(class, name)
    local parts = setmetatable({}, { __mode = 'k' })    -- Player -> the part
    api.Extend('Player'):Property(name, function(player)
        local part = parts[player]
        if not part then
            part = class:New({ id = player.Id, player = player })
            parts[player] = part
        end
        return part
    end)
    class:Property('Player', function(self) return api.Data(self).player end)
    class:ToString(function(self) return class.name .. ' ' .. api.Data(self).id end)
end

function api.SkyPlayer(part)
    local id = api.Data(part).id
    return id, api.Player(id) ~= nil
end
local target = api.SkyPlayer
api.SkyPart(PlayerLoadingScreen, 'LoadingScreen')

local function line(where, value)
    if value == nil then return nil end
    api.Arg(where, 1, value, 'string', 'text')
    if #value > MAX_TEXT then
        api.Fail('%s: the text must be at most %d bytes, not %d', where, MAX_TEXT, #value)
    end
    return value
end

PlayerLoadingScreen:Method('Show', function(self, options)
    local where = 'loadingScreen:Show'
    local id, here = target(self)
    options = api.Arg(where, 1, options, 'table?', 'options') or {}
    for key in pairs(options) do
        if key ~= 'text' and key ~= 'limit' then
            api.Unknown('A loading screen option', key, { 'text', 'limit' })
        end
    end
    local text = line(where, options.text)
    local limit = api.SkyNumber(where, 1, 'limit', options.limit, MIN_LIMIT, MAX_LIMIT)
    if not here then return api.SkyPromise(where, nil, 'gone') end
    return api.SkyPromise(where, P.screenShow(id, text, limit))
end)

PlayerLoadingScreen:Method('Hide', function(self)
    local where = 'loadingScreen:Hide'
    local id, here = target(self)
    if not here then return api.SkyPromise(where, nil, 'gone') end
    return api.SkyPromise(where, P.screenHide(id))
end)

PlayerLoadingScreen:Method('SetText', function(self, text)
    local where = 'loadingScreen:SetText'
    local id, here = target(self)
    text = line(where, text)
    if not here then return false, 'gone' end
    return P.screenText(id, text)
end)

PlayerLoadingScreen:Method('IsShown', function(self)
    local id, here = target(self)
    if not here then return nil end
    return (P.skyTold(id))
end)

PlayerLoadingScreen:Method('Release', function(self)
    local id, here = target(self)
    if not here then return false, 'gone' end
    return P.screenRelease(id)
end)

-- Rust fires them with (player id) when the player's game says so (skycamera.lua's too).
function api.SkyHookPlayer(playerId)
    local who = api.Player(playerId)
    if who == nil then return end
    return who
end
LoadingScreen:Hook('OnShown', { from = api.SkyHookPlayer })
LoadingScreen:Hook('OnHidden', { from = api.SkyHookPlayer })
