-- Copyright (c) 2026 ROME VI and the ROME VI contributors.
-- SPDX-License-Identifier: MIT

-- Native (4): the game's own functions, run in one player's game.
--
-- On the server the global `Native` has only `Native.Out` and `Native.Struct`; a native hangs
-- off the player whose
-- game runs it: `player.Native.Ped.NAME(...)` sends the call and goes on, and
-- `player.Native.Await.Ped.NAME(...)` waits in the thread for the game's answer.
--
-- Arguments, by what the script gives (the rules in-game functions share, ingame/api.lua):
--   a Player                     {"player": id}: their ped in the game that runs the call
--   a Vehicle, Ped, Object...    {"entity": id}: that game's entity for the shared one
--   a handle a native gave       {"handle": its 32 hex digits}; only in the game it came from
--   Native.Out(kind)             {"out": kind}: room for the native to write into
--   Native.Struct(size, class)   {"struct": {size, class, bytes, set}}: a struct it reads or fills
--   a Vector3 or a Vector4       {"x", "y", "z"}
--   anything else                as it is; the server checks it against the native's signature
-- Results: an entity is a handle (an opaque value, one per entity and game), a vector a
-- Vector3, what an out parameter got follows the native's own result; a struct an awaited call
-- was given is updated with what the game left in it, and returned in its place.
--
-- For the other files: api.NativeOut(value) is the kind of an Out marker (nil when it is not
-- one), api.NativeStruct(value) whether a value is a Native.Struct; api.Handle(player, guid) and
-- api.HandleOf(value) make and read handles.
local api, P = ...
local select, type, rawequal, rawget, setmetatable, tostring, error = select, type, rawequal,
    rawget, setmetatable, tostring, error
local pack, unpack, mathtype = table.pack, table.unpack, math.type
local running, wake = coroutine.running, P.wake

local OUT = { __name = 'Native.Out' }
OUT.__tostring = function(out) return ("Native.Out('%s')"):format(tostring(rawget(out, 1))) end
OUT.__index = function(_, key) api.Fail("Native.Out has no '%s': give it to a native", tostring(key)) end
OUT.__newindex = function() api.Fail('Native.Out cannot be changed') end
local KINDS = { int = true, float = true, bool = true, vector3 = true, entity = true, guid = true }
local outs = setmetatable({}, { __mode = 'k' })

function api.NativeOut(value)
    return type(value) == 'table' and outs[value] or nil
end

-- Handles: one per entity and game, so that they compare with == and work as table keys.
local HANDLE = { __name = 'handle' }
local handles = setmetatable({}, { __mode = 'k' })   -- handle -> { player, guid }
local byGuid = setmetatable({}, { __mode = 'v' })    -- 'player guid' -> handle
HANDLE.__tostring = function(handle)
    local found = handles[handle]
    return ('Handle %s (player %s)'):format(found.guid, tostring(found.player))
end
HANDLE.__index = function()
    api.Fail("a handle is a game's own value for an entity: give it to that game's natives")
end
HANDLE.__newindex = HANDLE.__index

function api.Handle(player, guid)
    local key = tostring(player) .. ' ' .. guid
    local found = byGuid[key]
    if not found then
        found = setmetatable({}, HANDLE)
        handles[found] = { player = player, guid = guid }
        byGuid[key] = found
    end
    return found
end

function api.HandleOf(value)
    return type(value) == 'table' and handles[value] or nil
end

local Native = api.Group('Native', {
    -- Native.Ped on the server: natives run in a player's game.
    missing = function(key)
        if type(key) ~= 'string' or key:lower() == 'out' or key:lower() == 'struct' then return nil end
        if P.nativeDomain(key) then
            api.Fail("natives run in a player's game: use player.Native.%s.NAME(...), or call it inside an in-game function", key)
        end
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

-- Structs (Native.Struct): a struct's size, class, the bytes the game left in it (hex) and the
-- fields set since, in order. Packing and reading are the natives table's (P.structGet, and the
-- call's own checks), so that both runtimes agree.
local STRUCT = { __name = 'Native.Struct' }
local structs = setmetatable({}, { __mode = 'k' })
local MAX_STRUCT = 512

function api.NativeStruct(value)
    return type(value) == 'table' and structs[value] ~= nil
end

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

-- What a Set field's value is checked against, by kind.
local function settable(kind, value)
    if kind == 'int' or kind == 'byte' or kind == 'int64' then return mathtype(value) == 'integer' end
    if kind == 'float' then return type(value) == 'number' end
    if kind == 'bool' then return type(value) == 'boolean' end
    if kind == 'hash' then return mathtype(value) == 'integer' or type(value) == 'string' end
    if kind == 'vector3' then return api.Is(value, 'Vector3') end
    if kind == 'string' then return type(value) == 'string' end
    return value == nil or handles[value] ~= nil or api.Is(value, 'Player') or api.Is(value, 'Entity')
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
    if kind == 'entity' then return value and api.Handle(found.player, value) or nil end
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

-- An entity field's value as the wire takes it, for a call to `player`'s game.
local function entity(value, player, where, index)
    if value == nil then return false end
    local handle = handles[value]
    if handle then
        if handle.player ~= player then
            api.Fail("%s: argument %d is a handle of player %s's game, which means nothing in player %s's: give the API object instead",
                where, index, tostring(handle.player), tostring(player))
        end
        return { handle = handle.guid }
    end
    if api.Is(value, 'Player') then return { player = value.Id } end
    return { entity = value.Id }
end

local function structWire(found, player, where, index)
    local set
    for i = 1, #found.set do
        local field = found.set[i]
        local value = field.value
        if field.kind == 'entity' then
            value = entity(value, player, where, index)
        elseif field.kind == 'vector3' then
            value = { x = value.x, y = value.y, z = value.z }
        end
        set = set or {}
        set[i] = { field.offset, field.kind, value }
    end
    return { struct = { size = found.size, class = found.class, bytes = found.bytes, set = set } }
end

-- One argument as the wire takes it, for a call to `player`'s game.
local function argument(value, player, where, index)
    if type(value) ~= 'table' then return value end
    local kind = outs[value]
    if kind then return { out = kind } end
    local found = structs[value]
    if found then return structWire(found, player, where, index) end
    if handles[value] then return entity(value, player, where, index) end
    if api.Is(value, 'Player') then return { player = value.Id } end
    if api.Is(value, 'Entity') then return { entity = value.Id } end
    if api.Is(value, 'Vector3') or api.Is(value, 'Vector4') then
        return { x = value.x, y = value.y, z = value.z }
    end
    local name = api.ClassOf(value)
    if name then api.Fail('%s: argument %d: a %s cannot be given to a native', where, index, name) end
    return value
end

-- A result as a script sees it; `given` is the structs the call was given, in order.
local function result(value, player, given)
    if type(value) == 'string' then return api.Handle(player, value) end
    if type(value) == 'table' and type(value.struct) == 'string' and given[1] then
        local struct = table.remove(given, 1)
        local found = structs[struct]
        found.bytes, found.set, found.player = value.struct, {}, player
        return struct
    end
    if type(value) == 'table' and type(value.x) == 'number' and type(value.y) == 'number'
        and type(value.z) == 'number' then
        return api.Vector(3, value.x, value.y, value.z)
    end
    return value
end

local function results(player, list, given)
    for i = 1, list.n do list[i] = result(list[i], player, given) end
    return unpack(list, 1, list.n)
end

local function call(player, hash, name, where, wait, ...)
    local n = select('#', ...)
    local args = { ... }
    local given = {}
    for i = 1, n do
        if structs[args[i]] then given[#given + 1] = args[i] end
        args[i] = argument(args[i], player, where, i)
    end
    if not wait then
        local ok, why = P.nativeCall(player, hash, nil, unpack(args, 1, n))
        if not ok then api.Fail('%s', why) end
        return
    end
    if not api.CanWait() then
        api.Wait(0, where) -- raises: it names where waiting works
    end
    -- The thread sleeps until the answer wakes it; every ending answers (the game's answer, no
    -- answer in time, the player leaving).
    local answer
    local thread = running()
    local ok, why = P.nativeCall(player, hash, function(...)
        answer = pack(...)
        wake(thread)
    end, unpack(args, 1, n))
    if not ok then api.Fail('%s', why) end
    repeat api.Park(where) until answer
    local status = answer[1]
    if status == 'ok' then
        return results(player, pack(unpack(answer, 2, answer.n)), given)
    elseif status == 'left' then
        error(api.Quiet(answer[2]), 0)
    end
    api.Fail('%s', answer[2])
end

-- The table of one domain for one player's game.
local function domain(player, name, wait)
    local prefix = wait and 'player.Native.Await.' or 'player.Native.'
    local functions = {}
    local view = {}
    setmetatable(view, {
        __index = function(_, key)
            if type(key) ~= 'string' then api.Fail('Native.%s has no %s', name, tostring(key)) end
            local found = functions[key]
            if found then return found end
            local hash, native = P.nativeFind(name, key)
            if not hash then api.Fail('%s', native) end
            local where = prefix .. name .. '.' .. native
            found = function(...)
                if rawequal((...), view) then
                    api.Fail('%s: natives are called with a dot: %s(...)', where, where)
                end
                return call(player, hash, native, where, wait, ...)
            end
            functions[key] = found
            return found
        end,
        __newindex = function() api.Fail('Native.%s cannot be changed', name) end,
        __tostring = function() return prefix .. name end,
    })
    return view
end

local function natives(player, wait)
    local domains = {}
    local view = {}
    setmetatable(view, {
        __index = function(_, key)
            if not wait and key == 'Await' then
                local awaiting = natives(player, true)
                rawset(view, 'Await', awaiting)
                return awaiting
            end
            if type(key) ~= 'string' or not P.nativeDomain(key) then
                if key == 'Out' or key == 'Struct' then
                    api.Fail('player.Native.%s: Native.%s is on the global Native', key, key)
                end
                api.Fail('%s', P.noDomain(tostring(key)))
            end
            local found = domains[key]
            if not found then
                found = domain(player, key, wait)
                domains[key] = found
            end
            return found
        end,
        __newindex = function() api.Fail('player.Native cannot be changed') end,
        __tostring = function() return wait and 'player.Native.Await' or 'player.Native' end,
    })
    return view
end

local views = setmetatable({}, { __mode = 'k' })

api.Extend('Player'):Property('Native', function(player)
    local found = views[player]
    if not found then
        found = natives(player.Id, false)
        views[player] = found
    end
    return found
end)
