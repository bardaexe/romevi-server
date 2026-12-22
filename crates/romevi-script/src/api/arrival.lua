-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Arrival (3.1): a player while they connect, before their seat. Handed to
-- `Player.OnConnecting` and `Player.OnConnectingEnded`, and listed by `Player.GetArrivals()`;
-- no global name. One object per arrival; its private state is
-- `{ id, name, account, identifiers }`, which stays readable after the arrival ended.
--
-- The server adds the primitives (crates/romevi-server/src/resources/api/arrival.rs); without
-- them (the runtime's own tests) an arrival is never waiting.
--
-- For the other files: api.Arrival(state) is the object for a `{ id, name, account,
-- identifiers }` the server handed over.
local api, P = ...
local type, ipairs, mathtype = type, ipairs, math.type

local Arrival = api.Class('Arrival', { var = 'arrival' })

-- The longest message a held player is shown, and the longest refusal, in bytes (the server's
-- limits).
local MAX_MESSAGE = 128
local MAX_REFUSAL = 256

function api.Arrival(state)
    return Arrival:Cached(state.id, function()
        return Arrival:New({
            id = state.id,
            name = state.name,
            account = state.account,
            identifiers = state.identifiers or {},
        })
    end)
end

local function id(self) return api.Data(self).id end

-- A message (nil allowed where `optional`: the framework's own words) and a progress (0 to 1,
-- nil for no bar), checked.
local function shown(where, message, progress, optional)
    message = api.Arg(where, 1, message, optional and 'string?' or 'string', 'message')
    if message ~= nil and (#message == 0 or #message > MAX_MESSAGE) then
        api.Fail('%s: argument 1 (message) is 1 to %d bytes, not %d', where, MAX_MESSAGE, #message)
    end
    if progress ~= nil then
        api.Arg(where, 2, progress, 'number', 'progress')
        if progress ~= progress or progress < 0 or progress > 1 then
            api.Fail('%s: argument 2 (progress) is 0 to 1, or nil for no bar', where)
        end
    end
    return message or '', progress
end

-- A reason word into a script's error, for the uses that are mistakes.
local function answer(where, ok, why)
    if why == 'not-asking' then
        api.Fail('%s: only in a Player.OnConnecting handler, before it first waits: by then they may be in', where)
    elseif why == 'not-holding' then
        api.Fail('%s: this resource does not hold them (arrival:Hold first)', where)
    end
    if ok then return true end
    return false, why
end

Arrival:Property('Name', function(self) return api.Data(self).name end)
Arrival:Property('Account', function(self) return api.Data(self).account end)

Arrival:Method('GetIdentifiers', function(self)
    local list = {}
    for i, identifier in ipairs(api.Data(self).identifiers) do list[i] = identifier end
    return list
end)

-- What the server's ACE lists say of them, by their identifiers (they have no player id yet):
-- the same answers `player:IsAdmin` and `player:IsAllowed` give once they are in.
Arrival:Method('IsAdmin', function(self)
    return P.identifiersAdmin(api.Data(self).identifiers) == true
end)

Arrival:Method('IsAllowed', function(self, object)
    api.Arg('arrival:IsAllowed', 1, object, 'string', 'object')
    local allowed, why = P.identifiersAllowed(api.Data(self).identifiers, object)
    if allowed == nil then api.Fail('arrival:IsAllowed: %s', why) end
    return allowed
end)

Arrival:Method('IsWaiting', function(self)
    return P.arrivalWaiting ~= nil and P.arrivalWaiting(id(self)) == true
end)

Arrival:Method('Hold', function(self, message, progress)
    local where = 'arrival:Hold'
    message, progress = shown(where, message, progress, true)
    if not P.arrivalHold then return answer(where, false, 'not-asking') end
    return answer(where, P.arrivalHold(id(self), message, progress))
end)

Arrival:Method('SetMessage', function(self, message, progress)
    local where = 'arrival:SetMessage'
    message, progress = shown(where, message, progress, false)
    if not P.arrivalShow then return false, 'gone' end
    return answer(where, P.arrivalShow(id(self), message, progress))
end)

Arrival:Method('Allow', function(self)
    if not P.arrivalAllow then return false, 'gone' end
    return answer('arrival:Allow', P.arrivalAllow(id(self)))
end)

Arrival:Method('Refuse', function(self, message)
    local where = 'arrival:Refuse'
    message = api.Arg(where, 1, message, 'string?', 'message') or ''
    if #message > MAX_REFUSAL then
        api.Fail('%s: argument 1 (message) is at most %d bytes, not %d', where, MAX_REFUSAL, #message)
    end
    if not P.arrivalRefuse then return false end
    return P.arrivalRefuse(id(self), message) == true
end)

Arrival:Method('GetPlayer', function(self)
    if not P.arrivalPlayer then return nil end
    local player = P.arrivalPlayer(id(self))
    if mathtype(player) ~= 'integer' then return nil end
    return api.Player(player)
end)

Arrival:ToString(function(self)
    local state = api.Data(self)
    return ('Arrival %d (%s)'):format(state.id, state.name)
end)

-- Crossing to another resource: that resource's object for the same arrival.
Arrival:Transfer(function(arrival)
    local state = api.Data(arrival)
    local identifiers = {}
    for i, identifier in ipairs(state.identifiers) do identifiers[i] = identifier end
    return { id = state.id, name = state.name, account = state.account, identifiers = identifiers }
end, function(state)
    if type(state) ~= 'table' then return nil end
    return api.Arrival(state)
end)
