-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

-- The scripting API inside an in-game function (5.2): Native, Thread.Wait, Timer.Now and
-- Timer.ServerNow, Key, Nui, Server.Report and Server.OnMessage, and Resource.Name, beside Json,
-- Hash and the vectors (their own files, which the server runs too). It runs in each resource's
-- Lua state in a player's game, after class.lua and those files; classes/ingamefunction.rs
-- (`load_game`) runs it.
--
-- The game's primitives (ingame/game.rs): structGet(hex, size, offset, kind) -> value or nil,
-- why (Native.Struct's Get); nativeInvoke(hash, ...) -> true, results... or
-- false, why; keyCode(key) -> code or nil, why; keyState(which, code); report(data) -> boolean;
-- currentTask(); onMessage(task, fn); serverNow() -> integer or nil; nuiSend(data);
-- nuiFocus(focus, cursor); nuiCallback(name, fn); nuiCallbackEnd(name); actAs(task). The runner
-- calls P.inward and P.outward on what crosses (5.4), and P.runEnded(task) when a run ends.
local api, P = ...
local type, select, next, ipairs, tostring, setmetatable, rawequal, error = type, select, next,
    ipairs, tostring, setmetatable, rawequal, error
local unpack, remove, mathtype = table.unpack, table.remove, math.type

-- Handles: the game's own values for its entities, one per entity, so that == works.
local HANDLE = { __name = 'handle' }
local guids = setmetatable({}, { __mode = 'k' })   -- handle -> guid
local byGuid = setmetatable({}, { __mode = 'v' })  -- guid -> handle
local wires = setmetatable({}, { __mode = 'k' })   -- handle -> how a native is given it
local structs = setmetatable({}, { __mode = 'k' }) -- Native.Struct -> its state (below)
HANDLE.__tostring = function(handle) return 'Handle ' .. guids[handle] end
HANDLE.__index = function()
    api.Fail("a handle is the game's own value for an entity: give it to a native")
end
HANDLE.__newindex = HANDLE.__index

local function handle(guid)
    local found = byGuid[guid]
    if not found then
        found = setmetatable({}, HANDLE)
        guids[found] = guid
        byGuid[guid] = found
        wires[found] = { handle = guid }
    end
    return found
end

-- What crosses from the server (arguments, Server.OnMessage data, page calls): a handle the
-- game made of an API object, and vectors.
local function inward(value, depth)
    if type(value) ~= 'table' or depth > 32 or api.ClassOf(value) then return value end
    local guid = value['romevi:handle']
    if type(guid) == 'string' and next(value, next(value)) == nil then return handle(guid) end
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

-- What crosses to the server (results, Server.Report, the page): JSON's values and vectors.
local function outward(value, where, depth, seen)
    local kind = type(value)
    if kind == 'table' then
        if guids[value] then
            api.Fail("%s: a handle means nothing outside this game; send what you need of it, such as a position", where)
        end
        if structs[value] then
            api.Fail('%s: a Native.Struct is for natives; send what you need of it with Get', where)
        end
        local name = api.ClassOf(value)
        if name then
            local convert = api.ToJson[name]
            if convert then return convert(value) end
            api.Fail('%s: a %s cannot be sent', where, name)
        end
        if depth > 32 then api.Fail('%s: tables nest more than 32 deep', where) end
        if seen[value] then api.Fail('%s: a table that contains itself cannot be sent', where) end
        seen[value] = true
        local copy = {}
        for k, v in next, value do
            copy[outward(k, where, depth + 1, seen)] = outward(v, where, depth + 1, seen)
        end
        seen[value] = nil
        return copy
    elseif kind == 'function' or kind == 'thread' or kind == 'userdata' then
        api.Fail('%s: a %s cannot be sent', where, kind)
    end
    return value
end

function P.inward(value) return inward(value, 0) end
function P.outward(value) return outward(value, "the function's results", 0, {}) end
-- For the other in-game files: `value` as it leaves for the page, `where` naming the call.
function P.sending(value, where) return outward(value, where, 0, {}) end
-- For the other in-game files: the game's own value behind a handle, or nil for what is not one.
function P.guidOf(value) return guids[value] end

-- Native (4.6) -----------------------------------------------------------------------------

local OUT = { __name = 'Native.Out' }
OUT.__tostring = function(out) return ("Native.Out('%s')"):format(tostring(out[1])) end
local KINDS = { int = true, float = true, bool = true, vector3 = true, entity = true, guid = true }
local outs = setmetatable({}, { __mode = 'k' })

-- Structs (Native.Struct): a struct's size, class, the bytes the game left in it (hex) and the
-- fields set since, in order. Packing and reading are the natives table's (P.structGet, and the
-- call's own checks), as on the server.
local STRUCT = { __name = 'Native.Struct' }
local MAX_STRUCT = 512
local WIDTHS = { int = 4, float = 4, bool = 4, byte = 1, hash = 4, int64 = 8, vector3 = 12, entity = 16 }

local function fieldOf(where, struct, offset, kind)
    local found = structs[struct]
    if not found then api.Fail('%s: call it with a colon: struct:%s(...)', where, where:match('%w+$')) end
    if mathtype(offset) ~= 'integer' or offset < 0 or offset >= found.size then
        api.Fail('%s: argument 1 (offset) must be a whole number from 0 to %d, not %s', where,
            found.size - 1, tostring(offset))
    end
    if not (WIDTHS[kind] or kind == 'string') then
        api.Fail("%s: argument 2 (kind) must be 'int', 'float', 'bool', 'byte', 'hash', 'int64', 'vector3', 'entity' or 'string', not %s",
            where, tostring(kind))
    end
    return found
end

local function settable(kind, value)
    if kind == 'int' or kind == 'byte' or kind == 'int64' then return mathtype(value) == 'integer' end
    if kind == 'float' then return type(value) == 'number' end
    if kind == 'bool' then return type(value) == 'boolean' end
    if kind == 'hash' then return mathtype(value) == 'integer' or type(value) == 'string' end
    if kind == 'vector3' then return api.Is(value, 'Vector3') end
    if kind == 'string' then return type(value) == 'string' end
    return value == nil or guids[value] ~= nil
end

function STRUCT.Set(struct, offset, kind, value)
    local found = fieldOf('Native.Struct.Set', struct, offset, kind)
    if not settable(kind, value) then
        api.Fail('Native.Struct.Set: argument 3 (value) is not a %s field\'s value: %s', kind, tostring(value))
    end
    local width = WIDTHS[kind] or #value + 1
    if offset + width > found.size then
        api.Fail('Native.Struct.Set: a %d-byte %s at %d is past the struct\'s %d bytes', width, kind,
            offset, found.size)
    end
    found.set[#found.set + 1] = { offset = offset, kind = kind, value = value }
    return struct
end

function STRUCT.Get(struct, offset, kind)
    local found = fieldOf('Native.Struct.Get', struct, offset, kind)
    for i = #found.set, 1, -1 do
        local field = found.set[i]
        if field.offset == offset and field.kind == kind then return field.value end
    end
    local value, why = P.structGet(found.bytes, found.size, offset, kind)
    if why then api.Fail('Native.Struct.Get: %s', why) end
    if kind == 'entity' then return value and handle(value) or nil end
    if kind == 'vector3' then return api.Vector(3, value.x, value.y, value.z) end
    return value
end

STRUCT.__index = function(struct, key)
    if key == 'Size' then return structs[struct].size end
    if key == 'Set' or key == 'Get' then return STRUCT[key] end
    api.Fail("Native.Struct has no '%s'", tostring(key))
end
STRUCT.__newindex = function() api.Fail('Native.Struct is changed with Set') end
STRUCT.__tostring = function(struct) return ('Native.Struct(%d)'):format(structs[struct].size) end

local function structWire(found)
    local set
    for i = 1, #found.set do
        local field = found.set[i]
        local value = field.value
        if field.kind == 'entity' then
            value = value == nil and false or { handle = guids[value] }
        elseif field.kind == 'vector3' then
            value = { x = value.x, y = value.y, z = value.z }
        end
        set = set or {}
        set[i] = { field.offset, field.kind, value }
    end
    return { struct = { size = found.size, class = found.class, bytes = found.bytes, set = set } }
end

local function argument(value, where, index)
    if type(value) ~= 'table' then return value end
    local wire = wires[value]
    if wire then return wire end
    local kind = outs[value]
    if kind then return { out = kind } end
    local found = structs[value]
    if found then return structWire(found) end
    if api.Is(value, 'Vector3') or api.Is(value, 'Vector4') then
        return { x = value.x, y = value.y, z = value.z }
    end
    local name = api.ClassOf(value)
    if name then api.Fail('%s: argument %d: a %s cannot be given to a native', where, index, name) end
    return value
end

-- A result as a script sees it; `given` is the structs the call was given, in order, or nil.
local function result(value, given)
    local kind = type(value)
    if kind == 'string' then return byGuid[value] or handle(value) end
    if kind ~= 'table' then return value end
    if given and type(value.struct) == 'string' and given[1] then
        local struct = remove(given, 1)
        local found = structs[struct]
        found.bytes, found.set = value.struct, {}
        return struct
    end
    local x, y, z = value.x, value.y, value.z
    if type(x) == 'number' and type(y) == 'number' and type(z) == 'number' then
        return api.Vector(3, x, y, z)
    end
    return value
end

-- What a script gets of a native's answer. Nearly every native gives nothing or one thing, so
-- those need no table.
local function results(given, ran, ...)
    if not ran then api.Fail('%s', (...)) end
    local n = select('#', ...)
    if n == 0 then return end
    if n == 1 then return result((...), given) end
    local answer = { ... }
    for i = 1, n do answer[i] = result(answer[i], given) end
    return unpack(answer, 1, n)
end

local invoke = P.nativeInvoke

local function call(hash, where, ...)
    local n = select('#', ...)
    if n == 0 then return results(nil, invoke(hash)) end
    local args, given = { ... }, nil
    for i = 1, n do
        local value = args[i]
        if type(value) == 'table' then
            if structs[value] then
                given = given or {}
                given[#given + 1] = value
            end
            args[i] = argument(value, where, i)
        end
    end
    return results(given, invoke(hash, unpack(args, 1, n)))
end

local domains = {}

local function domain(name)
    local found = domains[name]
    if found then return found end
    local functions = {}
    local view = {}
    setmetatable(view, {
        __index = function(_, key)
            if type(key) ~= 'string' then api.Fail('Native.%s has no %s', name, tostring(key)) end
            local fn = functions[key]
            if fn then return fn end
            local hash, native = P.nativeFind(name, key)
            if not hash then api.Fail('%s', native) end
            local where = 'Native.' .. name .. '.' .. native
            fn = function(...)
                if rawequal((...), view) then
                    api.Fail('%s: natives are called with a dot: %s(...)', where, where)
                end
                return call(hash, native, ...)
            end
            functions[key] = fn
            return fn
        end,
        __newindex = function() api.Fail('Native.%s cannot be changed', name) end,
        __tostring = function() return 'Native.' .. name end,
    })
    domains[name] = view
    return view
end

local Native = api.Group('Native', {
    missing = function(key)
        if type(key) ~= 'string' or key:lower() == 'out' or key:lower() == 'struct' then return nil end
        if P.nativeDomain(key) then return domain(key) end
        api.Fail('%s', P.noDomain(key))
    end,
})

Native:Function('Out', function(kind)
    if kind == nil then kind = 'int' end
    if mathtype(kind) == 'float' and kind == math.floor(kind) then kind = math.tointeger(kind) end
    if not (KINDS[kind] or (mathtype(kind) == 'integer' and kind >= 1 and kind <= 32)) then
        api.Fail("Native.Out: argument 1 (kind) must be 'int', 'float', 'bool', 'vector3', 'entity', 'guid' or a number of cells from 1 to 32, not %s", tostring(kind))
    end
    local out = setmetatable({ kind }, OUT)
    outs[out] = kind
    return out
end)

Native:Function('Struct', function(size, classHash)
    if mathtype(size) ~= 'integer' or size < 1 or size > MAX_STRUCT then
        api.Fail('Native.Struct: argument 1 (size) must be a whole number from 1 to %d, not %s',
            MAX_STRUCT, tostring(size))
    end
    if classHash ~= nil and mathtype(classHash) ~= 'integer' and type(classHash) ~= 'string' then
        api.Fail('Native.Struct: argument 2 (class) must be a hash or a name, not %s', tostring(classHash))
    end
    local struct = setmetatable({}, STRUCT)
    structs[struct] = { size = size, class = classHash, set = {} }
    return struct
end)

-- Thread, Timer, Resource ------------------------------------------------------------------

local Thread = api.Group('Thread')

Thread:Function('Wait', function(ms)
    ms = api.Arg('Thread.Wait', 1, ms, 'integer?', 'ms') or 0
    if ms < 0 then api.Fail('Thread.Wait: argument 1 (ms) must be 0 or more, not %d', ms) end
    api.Wait(ms, 'Thread.Wait')
end)

-- A class on the server; in a game it has only Now and ServerNow.
local Timer = api.Class('Timer', { var = 'timer' })
Timer:Function('Now', function() return P.now() end)
Timer:Function('ServerNow', function() return P.serverNow() end)

local Resource = api.Group('Resource')
Resource:Property('Name', function() return P.name end)

-- Key (3.28) -------------------------------------------------------------------------------

local Key = api.Group('Key')

local function key(where, value)
    local code, why = P.keyCode(value)
    if not code then api.Fail('%s: %s', where, why) end
    return code
end

Key:Function('IsDown', function(value) return P.keyState(0, key('Key.IsDown', value)) end)
Key:Function('WasPressed', function(value) return P.keyState(1, key('Key.WasPressed', value)) end)
Key:Function('WasReleased', function(value) return P.keyState(2, key('Key.WasReleased', value)) end)

-- Server (5.3) -----------------------------------------------------------------------------

local Server = api.Group('Server')

local function current(where)
    local task = P.currentTask()
    if not task then api.Fail("%s works inside an in-game function's run", where) end
    return task
end

Server:Function('Report', function(data)
    current('Server.Report')
    return P.report(outward(data, 'Server.Report', 0, {}))
end)

-- A run's messages go to the handlers it registered; they cannot wait.
local function deliver(task, data)
    local spec = P.hooks['Server.OnMessage ' .. task]
    if not spec then return end
    data = inward(data, 0)
    for _, entry in ipairs(spec.entries) do
        if not entry.removed then entry.fn(data) end
    end
end

Server:Hook('OnMessage', {
    key = function()
        local task = current('Server.OnMessage')
        P.onMessage(task, function(data) deliver(task, data) end)
        return tostring(task)
    end,
})

local endCallbacks -- (task): below, with the page's calls

function P.runEnded(task)
    api.UnlistenAll('Server.OnMessage ' .. tostring(task))
    endCallbacks(task)
end

-- Nui (3.26) -------------------------------------------------------------------------------

local Nui = api.Group('Nui')

Nui:Function('Send', function(data)
    P.nuiSend(outward(data, 'Nui.Send', 0, {}))
end)

Nui:Function('SetFocus', function(focus, cursor)
    api.Arg('Nui.SetFocus', 1, focus, 'boolean', 'focus')
    api.Arg('Nui.SetFocus', 2, cursor, 'boolean?', 'cursor')
    P.nuiFocus(focus, cursor == true)
end)

-- The page's calls: name -> the runs that answer it, the first one first. Each run has handlers
-- of its own for a name, so that they go when it ends.
local answering = {}

local function callbackKey(task, name) return task .. ' ' .. name end

-- The page's call `name`: the first handler's answer, given as the run that registered it.
local function answer(name, body, reply)
    for _, task in ipairs(answering[name] or {}) do
        local spec = P.hooks['Nui.OnCallback ' .. callbackKey(task, name)]
        for _, entry in ipairs(spec and spec.entries or {}) do
            if not entry.removed then
                P.actAs(task)
                reply(outward(entry.fn(inward(body, 0)), 'Nui.OnCallback', 0, {}))
                return
            end
        end
    end
    reply(nil)
end

-- Run `task` is over: its handlers go, and a name nobody here answers any more is the server's.
function endCallbacks(task)
    local over = {}
    for name, tasks in next, answering do
        for i, one in ipairs(tasks) do
            if one == task then
                remove(tasks, i)
                api.UnlistenAll('Nui.OnCallback ' .. callbackKey(task, name))
                if #tasks == 0 then over[#over + 1] = name end
                break
            end
        end
    end
    for _, name in ipairs(over) do
        answering[name] = nil
        P.nuiCallbackEnd(name)
    end
end

Nui:Hook('OnCallback', {
    key = function(name)
        api.Arg('Nui.OnCallback', 1, name, 'string', 'name')
        local task = current('Nui.OnCallback')
        P.nuiCallback(name, function(body, reply) answer(name, body, reply) end)
        local tasks = answering[name] or {}
        answering[name] = tasks
        for _, one in ipairs(tasks) do
            if one == task then return callbackKey(task, name) end
        end
        tasks[#tasks + 1] = task
        return callbackKey(task, name)
    end,
})

-- Voice (3.38) -----------------------------------------------------------------------------
-- How this game hears another player: muted here, or louder or quieter. Only this game changes;
-- the server, and every other player, hear as before.

local Voice = api.Group('Voice')

-- The loudest a player may be made, in percent; 100 is as they come.
local MAX_VOLUME = 200
-- The game's voice calls (`romevi_session::datagram::voice::local`).
local SET_MUTED, MUTED, SET_VOLUME, VOLUME = 1, 2, 3, 4

local function speaker(where, player)
    if mathtype(player) ~= 'integer' or player < 1 then
        api.Fail("%s: argument 1 (player) must be a player's id, not %s", where, tostring(player))
    end
    return player
end

-- The game's answer, or nil and why not.
local function ask(call, player, value)
    local answer, why = P.voiceLocal(call, player, value)
    if why ~= nil then return nil, why end
    return answer
end

Voice:Function('SetLocalMuted', function(player, muted)
    local where = 'Voice.SetLocalMuted'
    local id = speaker(where, player)
    api.Arg(where, 2, muted, 'boolean', 'muted')
    local done = ask(SET_MUTED, id, muted)
    if done == nil then return false, 'unsupported' end
    return done == true
end)

Voice:Function('IsLocalMuted', function(player)
    return ask(MUTED, speaker('Voice.IsLocalMuted', player)) == true
end)

Voice:Function('SetLocalVolume', function(player, percent)
    local where = 'Voice.SetLocalVolume'
    local id = speaker(where, player)
    if mathtype(percent) ~= 'integer' or percent < 0 or percent > MAX_VOLUME then
        api.Fail('%s: argument 2 (percent) must be a whole number from 0 to %d, not %s', where,
            MAX_VOLUME, tostring(percent))
    end
    local done = ask(SET_VOLUME, id, percent)
    if done == nil then return false, 'unsupported' end
    return done == true
end)

Voice:Function('GetLocalVolume', function(player)
    return ask(VOLUME, speaker('Voice.GetLocalVolume', player)) or 100
end)
