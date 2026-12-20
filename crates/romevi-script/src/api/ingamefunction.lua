-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- InGameFunction, Task, TaskGroup (3.29) and ROME VI's own in-game functions (5.5): code of the
-- resource that runs in players' games.
--
-- What crosses to a game (arguments, task:Send) and back (results, Server.Report) is JSON:
-- tables, strings, numbers, booleans and vectors. API objects go as {"romevi:player": id} and
-- {"romevi:entity": id}, which the game turns into its handle for them (nil when it does not
-- have it); a handle a native of that same game gave goes as itself. A table of the script's
-- own may not use those keys.
--
-- The primitives (ingame/server.rs): fnDefine(fn) -> hash; fnStart(player, function, ...) ->
-- task id, why; fnEveryone(function, ...) -> group id; fnSend(id, data);
-- fnCancel(id); fnGroupTask(group, player) -> task id; fnJoined(player); keyCode(key). The
-- runtime calls back P.fnSettle(id, status, ...) and P.fnReport(task, group, player, data),
-- which returns what to run: { fn = handler, n, ... } or { hook = id, n, ... }.
local api, P = ...
local select, type, next, tostring, error, setmetatable = select, type, next, tostring, error,
    setmetatable
local pack, unpack, insert, mathtype = table.pack, table.unpack, table.insert, math.type

local RESERVED = { ['romevi:player'] = true, ['romevi:entity'] = true, ['romevi:handle'] = true }

-- A value as the wire carries it to `player`'s game (nil: to every game).
local function outward(value, player, where, depth, seen)
    local kind = type(value)
    if kind == 'table' then
        local handle = api.HandleOf(value)
        if handle then
            if player == nil or handle.player ~= player then
                api.Fail("%s: a handle means something only in the game it came from: give the API object instead", where)
            end
            return { ['romevi:handle'] = handle.guid }
        end
        if api.Is(value, 'Player') then return { ['romevi:player'] = value.Id } end
        if api.Is(value, 'Entity') then return { ['romevi:entity'] = value.Id } end
        local name = api.ClassOf(value)
        if name then
            local convert = api.ToJson and api.ToJson[name]
            if convert then return convert(value) end
            api.Fail("%s: a %s cannot cross to a player's game; send what you need of it", where, name)
        end
        if api.NativeOut(value) then api.Fail('%s: Native.Out is for natives', where) end
        if api.NativeStruct(value) then api.Fail('%s: a Native.Struct is for natives', where) end
        if depth > 32 then api.Fail('%s: tables nest more than 32 deep', where) end
        if seen[value] then api.Fail('%s: a table that contains itself cannot cross', where) end
        seen[value] = true
        local copy = {}
        for k, v in next, value do
            if RESERVED[k] then api.Fail("%s: the key '%s' is ROME VI's own", where, k) end
            copy[outward(k, player, where, depth + 1, seen)] = outward(v, player, where, depth + 1, seen)
        end
        seen[value] = nil
        return copy
    elseif kind == 'function' or kind == 'thread' or kind == 'userdata' then
        api.Fail("%s: a %s cannot cross to a player's game", where, kind)
    end
    return value
end
api.InGameOutward = outward

-- A value that came back from a game: its vectors made (`{x, y, z}` is a Vector3).
local function inward(value, depth)
    if type(value) ~= 'table' or depth > 32 then return value end
    local x, y, z, w = value.x, value.y, value.z, value.w
    if type(x) == 'number' and type(y) == 'number' then
        local count = 0
        for _ in next, value do count = count + 1 end
        if count == 2 then return api.Vector(2, x, y) end
        if count == 3 and type(z) == 'number' then return api.Vector(3, x, y, z) end
        if count == 4 and type(z) == 'number' and type(w) == 'number' then
            return api.Vector(4, x, y, z, w)
        end
    end
    local copy = {}
    for k, v in next, value do copy[k] = inward(v, depth + 1) end
    return copy
end

local function inwards(...)
    local values = pack(...)
    for i = 1, values.n do values[i] = inward(values[i], 0) end
    return values
end

-- The player a run is for: a Player or its id.
local function playerOf(where, value)
    if api.Is(value, 'Player') then return value.Id, value end
    local id = api.Arg(where, 1, value, 'integer', 'player')
    return id, api.Player(id)
end

-- Tasks ---------------------------------------------------------------------------------------

local Task = api.Class('Task', { extends = 'Promise', var = 'task' })
local tasks = {}       -- id -> task, while it runs
local groups = {}      -- id -> group, until cancelled

local function newTask(id, player, playerId, group)
    local state = api.PromiseState()
    state.id, state.player, state.playerId, state.group, state.reports = id, player, playerId, group, {}
    local task = Task:New(state)
    tasks[id] = task
    return task
end

local function settleTask(task, status, values)
    local state = api.Data(task)
    if state.state ~= 'pending' then return end
    tasks[state.id] = nil
    if status == 'ok' then
        api.Resolve(task, unpack(values, 1, values.n))
    else
        state.quiet = status == 'left' or status == 'stopped'
        -- Never an unhandled rejection: a failure in the game is on the console already, and
        -- the others (cancelled, left, stopped) were asked for or are quiet.
        state.handled = true
        api.Reject(task, values[1])
    end
end

Task:Property('Player', function(self) return api.Data(self).player end)

Task:Method('Await', function(self)
    local state = api.Data(self)
    while state.state == 'pending' do api.Wait(0, 'task:Await') end
    if state.state == 'rejected' then
        if state.quiet then error(api.Quiet(state.values[1]), 0) end
        error(state.values[1], 0)
    end
    return unpack(state.values, 1, state.values.n)
end)

Task:Method('OnReport', function(self, fn)
    api.Arg('task:OnReport', 1, fn, 'function', 'fn')
    insert(api.Data(self).reports, fn)
    return self
end)

-- A report limit: `count` nil lifts it, else 1 to MAX_REPORT_COUNT in 1 to MAX_REPORT_WINDOW ms.
local MAX_REPORT_COUNT, MAX_REPORT_WINDOW = 10000, 3600000

local function reportLimit(where, self, count, ms)
    count = api.Arg(where, 1, count, 'integer?', 'count')
    if count ~= nil then
        ms = api.Arg(where, 2, ms, 'integer', 'milliseconds')
        if count < 1 or count > MAX_REPORT_COUNT then
            api.Fail('%s: argument 1 (count) must be 1 to %d, not %d', where, MAX_REPORT_COUNT, count)
        end
        if ms < 1 or ms > MAX_REPORT_WINDOW then
            api.Fail('%s: argument 2 (milliseconds) must be 1 to %d, not %d', where, MAX_REPORT_WINDOW, ms)
        end
    end
    P.fnReportLimit(api.Data(self).id, count, ms)
    return self
end

Task:Method('SetReportLimit', function(self, count, ms)
    return reportLimit('task:SetReportLimit', self, count, ms)
end)

Task:Method('Send', function(self, data)
    local state = api.Data(self)
    local wire = outward(data, state.playerId, 'task:Send', 0, {})
    if state.state == 'pending' then P.fnSend(state.id, wire) end
    return self
end)

Task:Method('Cancel', function(self)
    local state = api.Data(self)
    if state.state ~= 'pending' then return false end
    P.fnCancel(state.id)
    settleTask(self, 'cancelled', pack('cancelled'))
    return true
end)

Task:ToString(function(self)
    local state = api.Data(self)
    return ('Task %d (%s)'):format(state.id, state.state)
end)

local TaskGroup = api.Class('TaskGroup', { var = 'group', noun = 'task group' })

TaskGroup:Method('OnReport', function(self, fn)
    api.Arg('group:OnReport', 1, fn, 'function', 'fn')
    insert(api.Data(self).reports, fn)
    return self
end)

TaskGroup:Method('SetReportLimit', function(self, count, ms)
    return reportLimit('group:SetReportLimit', self, count, ms)
end)

TaskGroup:Method('Send', function(self, data)
    local state = api.Data(self)
    local wire = outward(data, nil, 'group:Send', 0, {})
    if state.running then P.fnSend(state.id, wire) end
    return self
end)

TaskGroup:Method('Cancel', function(self)
    local state = api.Data(self)
    if not state.running then return false end
    state.running = false
    groups[state.id] = nil
    P.fnCancel(state.id)
    for id, task in next, tasks do
        if api.Data(task).group == state.id then settleTask(task, 'cancelled', pack('cancelled')) end
    end
    return true
end)

TaskGroup:Method('GetTask', function(self, player)
    local state = api.Data(self)
    local id, object = playerOf('group:GetTask', player)
    local task = P.fnGroupTask(state.id, id)
    if not task then return nil end
    return tasks[task] or newTask(task, object, id, state.id)
end)

TaskGroup:ToString(function(self)
    local state = api.Data(self)
    return ('TaskGroup %d (%s)'):format(state.id, state.running and 'running' or 'cancelled')
end)

-- Running -----------------------------------------------------------------------------------

-- Start `function` (a hash, or one of ROME VI's own) in one game.
local function start(where, function_, player, ...)
    local id, object = playerOf(where, player)
    local n = select('#', ...)
    local args = { ... }
    for i = 1, n do args[i] = outward(args[i], id, where, 0, {}) end
    local task, why = P.fnStart(id, function_, unpack(args, 1, n))
    local made = newTask(task, object, id, nil)
    if why then settleTask(made, 'left', pack(why)) end
    return made
end
api.StartInGame = start

local InGameFunction = api.Class('InGameFunction', {
    var = 'fn',
    noun = 'in-game function',
})

InGameFunction:Call(function(fn)
    api.Arg('InGameFunction', 1, fn, 'function', 'fn')
    local hash, why = P.fnDefine(fn)
    if not hash then api.Fail('InGameFunction: %s', why) end
    return InGameFunction:New({ hash = hash })
end)

-- The hash of an in-game function (nil: not one): ingame/server.rs names each by the globals
-- that hold it, so that the resource's in-game functions reach each other in the game.
function P.fnHashOf(value)
    if api.Is(value, 'InGameFunction') then return api.Data(value).hash end
end

InGameFunction:Method('Run', function(self, player, ...)
    return start('fn:Run', api.Data(self).hash, player, ...)
end)

InGameFunction:Method('RunForAll', function(self, ...)
    local n = select('#', ...)
    local args = { ... }
    for i = 1, n do args[i] = outward(args[i], nil, 'fn:RunForAll', 0, {}) end
    local id = P.fnEveryone(api.Data(self).hash, unpack(args, 1, n))
    local group = TaskGroup:New({ id = id, running = true, reports = {} })
    groups[id] = group
    return group
end)

InGameFunction:ToString(function(self)
    return 'InGameFunction ' .. api.Data(self).hash
end)

-- What the games answer -------------------------------------------------------------------------

function P.fnSettle(id, status, ...)
    local task = tasks[id]
    if not task then return end
    if status == 'ok' then
        settleTask(task, status, inwards(...))
    else
        settleTask(task, status, pack(...))
    end
end

-- Keys the server watches in every game: group id -> key code (Key.OnPressed, key.lua).
api.KeyGroups = api.KeyGroups or {}

function P.fnReport(id, group, player, data)
    data = inward(data, 0)
    local run = {}
    local code = group and api.KeyGroups[group]
    if code then
        local object = api.Player(player)
        if object then
            insert(run, { hook = (data and 'Key.OnPressed ' or 'Key.OnReleased ') .. code, n = 1, object })
        end
        return run
    end
    local whole = group and groups[group]
    if whole then
        local object = api.Player(player)
        for _, fn in next, api.Data(whole).reports do insert(run, { fn = fn, n = 2, object, data }) end
    end
    local task = tasks[id]
    if task then
        for _, fn in next, api.Data(task).reports do insert(run, { fn = fn, n = 1, data }) end
    end
    return run
end

-- ROME VI's own in-game functions, for one player ----------------------------------------------

local PlayerX = api.Extend('Player')

local function list(where, index, value, name)
    api.Arg(where, index, value, 'table?', name)
    local copy = {}
    for i, item in ipairs(value or {}) do
        if type(item) ~= 'string' and mathtype(item) ~= 'integer' then
            api.Fail('%s: argument %d (%s): each is a name or a number, not %s', where, index, name,
                type(item))
        end
        copy[i] = item
    end
    return copy
end

PlayerX:Method('Preload', function(self, what)
    local where = 'player:Preload'
    api.Arg(where, 1, what, 'table', 'what')
    local wire = {
        models = list(where, 1, what.models, 'models'),
        animDicts = list(where, 1, what.animDicts, 'animDicts'),
        timeout = api.Arg(where, 1, what.timeout, 'integer?', 'timeout') or 10000,
    }
    if what.collision ~= nil then
        local at = api.AsVector(3, where, 1, what.collision, 'collision')
        wire.collision = { x = at.x, y = at.y, z = at.z }
    end
    for key in next, what do
        if wire[key] == nil and key ~= 'collision' then
            api.Fail("%s: argument 1 (what) has no field '%s': models, animDicts, collision, timeout", where, tostring(key))
        end
    end
    return start(where, 'romevi:preload', self, wire)
end)

PlayerX:Method('DisableControls', function(self, controls, pad)
    local where = 'player:DisableControls'
    api.Arg(where, 1, controls, 'table', 'controls')
    local wire = list(where, 1, controls, 'controls')
    pad = api.Arg(where, 2, pad, 'integer?', 'pad') or 0
    return start(where, 'romevi:controls', self, wire, pad)
end)
