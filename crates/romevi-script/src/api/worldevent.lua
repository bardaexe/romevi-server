-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- WorldEvent (3.12.1): the game's own street events. One player's game runs each event's script; the
-- server keeps the event, its host, what it made and who takes part. An object names one event,
-- by its id; what it says of itself is read from the server each time.
local api, P = ...
local type, ipairs, mathtype = type, ipairs, math.type

local WorldEvent = api.Class('WorldEvent', { var = 'event' })

local function server(where)
    if not P.worldEvents then api.Fail('%s: street events need the server', where) end
end

-- The one object of an event, from `{ id, name, kind }`.
local function object(ref)
    if type(ref) ~= 'table' or mathtype(ref.id) ~= 'integer' then return nil end
    return WorldEvent:Cached(ref.id, function()
        return WorldEvent:New({ id = ref.id, name = ref.name, kind = ref.kind })
    end)
end

function api.WorldEvent(ref) return object(ref) end

-- What the server says of it now; nil once it is over.
local function state(event, where)
    server(where)
    return P.worldEvent(api.Data(event).id)
end

-- The events the server knows, by name, read once: they do not change while it runs.
local known
local function names(where)
    server(where)
    if not known then known = P.worldEventNames() end
    return known
end

-- `value` when the server knows an event of that name. The hint is looked for among the names with
-- the same first letter: comparing with all of them takes more than a script may do at once.
local function eventName(where, value)
    api.Arg(where, 1, value, 'string', 'name')
    local all = {}
    for _, event in ipairs(names(where)) do
        if event.name == value then return value end
        if event.name:sub(1, 1) == value:sub(1, 1) then all[#all + 1] = event.name end
    end
    local closest = api.Closest(value, all)
    api.Fail("%s: '%s' is no street event%s", where, value,
        closest and (" (did you mean '%s'?)"):format(closest) or '')
end

local function zoneName(where, value)
    api.Arg(where, 1, value, 'string', 'name')
    if #value < 1 or #value > 64 then
        api.Fail('%s: argument 1 (name) must be 1 to 64 bytes, not %d', where, #value)
    end
    return value
end

WorldEvent:Function('All', function()
    server('WorldEvent.All')
    local list = {}
    for i, ref in ipairs(P.worldEvents()) do list[i] = object(ref) end
    return list
end)

WorldEvent:Function('Get', function(id)
    server('WorldEvent.Get')
    api.Arg('WorldEvent.Get', 1, id, 'integer', 'id')
    for _, ref in ipairs(P.worldEvents()) do
        if ref.id == id then return object(ref) end
    end
    return nil
end)

WorldEvent:Function('GetNames', function()
    local list = {}
    for i, event in ipairs(names('WorldEvent.GetNames')) do
        list[i] = { name = event.name, kind = event.kind, available = event.available }
    end
    return list
end)

WorldEvent:Function('SetAllowed', function(name, allowed)
    local where = 'WorldEvent.SetAllowed'
    name = eventName(where, name)
    allowed = api.Arg(where, 2, allowed, 'boolean?', 'allowed')
    return P.worldEventAllowed(name, allowed ~= false)
end)

WorldEvent:Function('AddFreeZone', function(name, position, radius)
    local where = 'WorldEvent.AddFreeZone'
    name = zoneName(where, name)
    local centre, reach = api.Sphere(where, position, radius)
    if reach < 1 then api.Fail('%s: argument 3 (radius) must be 1 to 10000 m', where) end
    server(where)
    if not P.addWorldEventZone(name, centre[1], centre[2], centre[3], reach) then
        api.Fail('%s: the server has as many zones as it keeps', where)
    end
    return true
end)

WorldEvent:Function('RemoveFreeZone', function(name)
    local where = 'WorldEvent.RemoveFreeZone'
    name = zoneName(where, name)
    server(where)
    return P.removeWorldEventZone(name)
end)

WorldEvent:Property('Id', function(self) return api.Data(self).id end)
WorldEvent:Property('Name', function(self) return api.Data(self).name end)
WorldEvent:Property('Kind', function(self) return api.Data(self).kind end)

WorldEvent:Method('GetHost', function(self)
    local now = state(self, 'event:GetHost')
    return now and api.Player(now.host) or nil
end)

WorldEvent:Method('GetBucket', function(self)
    local now = state(self, 'event:GetBucket')
    return now and api.Bucket(now.bucket) or nil
end)

WorldEvent:Method('GetPosition', function(self)
    local now = state(self, 'event:GetPosition')
    if not now then return nil end
    return api.Vector(3, now.position[1], now.position[2], now.position[3])
end)

WorldEvent:Method('GetEntities', function(self)
    local now = state(self, 'event:GetEntities')
    local list = {}
    for _, id in ipairs(now and now.entities or {}) do list[#list + 1] = api.EntityOf(id) end
    return list
end)

WorldEvent:Method('GetPlayers', function(self)
    local now = state(self, 'event:GetPlayers')
    local list = {}
    for _, id in ipairs(now and now.players or {}) do list[#list + 1] = api.Player(id) end
    return list
end)

WorldEvent:Method('IsRunning', function(self)
    return state(self, 'event:IsRunning') ~= nil
end)

WorldEvent:Method('Cancel', function(self)
    server('event:Cancel')
    if P.cancelWorldEvent(api.Data(self).id) then return true end
    return false, 'gone'
end)

-- An event and a player: `(ref, id, ...)` as `(event, player, ...)`.
local function withPlayer(ref, id, ...)
    local event, player = object(ref), api.Player(id)
    if event and player then return event, player, ... end
end

WorldEvent:Hook('OnStarting', { asks = true, from = withPlayer })
WorldEvent:Hook('OnStarted', { from = object })
WorldEvent:Hook('OnPlayerTookPart', { from = withPlayer })
WorldEvent:Hook('OnRewarding', { asks = true, from = withPlayer })
WorldEvent:Hook('OnEnded', { from = function(ref, reason)
    local event = object(ref)
    if event then return event, reason end
end })

WorldEvent:ToString(function(self)
    local data = api.Data(self)
    return ('WorldEvent %d (%s)'):format(data.id, data.name)
end)
